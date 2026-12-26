//! Единый Sidebar: древо карты, чат выбранной цели и голосовая Поли.

mod chat;
mod chat_image;
mod composer;
mod evidence;
mod markdown;
mod mention;
pub(crate) mod model;
mod process;
pub(crate) mod branch;
pub(crate) mod result_report;
mod session_panel;
pub(crate) mod sessions;
mod settings;
pub(crate) mod state;
pub(crate) mod style;
pub(crate) mod text;
mod todo;
mod tree;

use std::collections::BTreeSet;
use std::time::Duration;

use polygram_core::{runtime::Published, Command, NodeKind, Scope};

pub use settings::render as render_settings;
pub(crate) use settings::render_poly_settings;
pub use state::{SidebarSnapshot, SidebarState};

use crate::app::{persistence, production::ProductionControl, PolygramApp};

/// Нарисовать панели до CentralPanel, сохранив холст рабочим центром справа.
pub fn render(app: &mut PolygramApp, ui: &mut egui::Ui, published: &Published) {
    let ctx = ui.ctx().clone();
    sync_with_live_map(app, published);
    if app.sidebar.tick_pending_replies() {
        ctx.request_repaint();
    }
    if app.sidebar.has_pending_replies() {
        ctx.request_repaint_after(Duration::from_millis(30));
    }
    app.sidebar
        .update_hover_previews(ctx.input(|input| input.pointer.hover_pos()));

    if let Some(action) = tree::show(ui, &mut app.sidebar, &published.geometry.objects) {
        app.highlighted_metric = None;
        app.selected_container = None;
        if action.kind == model::SidebarNodeKind::User {
            app.selected_objects.clear();
            app.sidebar.select_user();
        } else if action.kind == model::SidebarNodeKind::Agent {
            app.selected_objects.clear();
            app.sidebar.select_poly();
        } else {
            app.selected_objects = vec![action.object_id.clone()];
            app.sidebar.select_target(action.object_id.clone());
            app.focus_object(action.object_id.clone());
            app.sidebar.expanded.extend(model::ancestor_ids(
                &published.geometry.objects,
                &action.object_id,
            ));
        }
    }

    if app.sidebar.selected_tree.as_deref() == Some(model::USER_ROOT_ID) {
        process::show_user(ui, &mut app.sidebar);
        todo::render(app, &ctx);
        return;
    }
    let mut target = model::SidebarTarget::resolve(
        &published.geometry.objects,
        app.sidebar.selected_tree.as_deref(),
    );
    if target.kind == model::SidebarTargetKind::Poly {
        target.description.clone_from(&app.sidebar.poly_description);
    }
    if let Some(text) = app.voice.take_dictated(&target.id) {
        composer::insert_dictated(&ctx, &mut app.sidebar, &target.id, &text);
    }
    if app.voice.dictating() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    let voice_data = app
        .voice
        .panel_data(&target.id, app.calls_off(&target.id));
    let supervisor_children = if target.kind == model::SidebarTargetKind::Department {
        app.supervisor_children(&target.id)
    } else {
        Vec::new()
    };
    let recipients = app.allowed_message_targets(&target.id);
    let shown = app.sidebar.shown_session(&target.id).map(|session| session.id.clone()).unwrap_or_default();
    let claude_activity = app.claude.activity(&target.id, &shown);
    let waits_for_server = app.claude.waits_for_server(&target.id, &shown);
    let target_text_active =
        claude_activity.is_some() || app.voice.text_target_active(&target.id);
    let partial_answer = app.claude.partial_answer(&target.id, &shown).or_else(|| app.voice.partial_answer(&target.id));
    if target_text_active {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    let paused = app.is_object_paused(&target.id);
    let action = process::show(
        ui,
        &mut app.sidebar,
        &target,
        &voice_data,
        &supervisor_children,
        &recipients,
        target_text_active,
        claude_activity.as_deref(),
        partial_answer,
        waits_for_server,
        paused,
    );
    let writes_to_model = !app.sidebar.composer.trim().is_empty()
        && !app.sidebar.chat_entity(&target).is_person()
        && !app.sidebar.node_config(&target.id).claude.enabled;
    if writes_to_model {
        app.voice.prepare_text_helper();
    }
    if let Some(link) = action.open_session {
        open_linked_session(app, published, &link);
    }
    for widget_action in action.widget_actions {
        app.execute_chat_action(widget_action);
    }
    if action.pause {
        if let Err(error) = app.control_production(&target.id, ProductionControl::PauseToggle) {
            app.append_agent_chat(&target.id, error, "production-control-error", Vec::new());
        }
    }
    if action.single_cycle {
        if let Err(error) = app.control_production(&target.id, ProductionControl::SingleCycle) {
            app.append_agent_chat(&target.id, error, "production-control-error", Vec::new());
        }
    }
    if action.attach_files {
        app.pick_sidebar_attachments();
    }
    if action.send {
        app.submit_sidebar_text(&target);
    }
    if action.human_reply {
        app.submit_human_reply(&target);
    }
    if let Some((object_id, description)) = action.description_save {
        save_description(app, object_id, description);
    }
    if action.dictate {
        app.voice.toggle_dictation(&target.id);
    }
    if action.close_dictation_notice {
        app.voice.close_dictation_notice();
    }
    if action.talk {
        app.toggle_call(&target);
    }
    render_forward_picker(app, &ctx);
    result_report::render(app, &ctx);
    branch::render(app, &ctx);
    todo::render(app, &ctx);
}

/// Описание Отдела и Процесса принадлежит Engine, описание Поли — Sidebar: на карте её нет.
fn save_description(app: &mut PolygramApp, object_id: String, description: String) {
    if object_id == model::AGENT_ROOT_ID {
        app.sidebar.poly_description = description;
        persistence::save_now(app);
        return;
    }
    match app.engine.apply(
        Scope::Root,
        Command::SetObjectDescription {
            object: object_id,
            description,
        },
    ) {
        Ok(_) => {
            app.sync_canvas_from_engine();
            persistence::save_now(app);
        }
        Err(error) => eprintln!("Не удалось сохранить описание объекта: {error}"),
    }
}

/// Переход к исходной сессии: выбирает её узел тем же путём, что и клик в дереве.
fn open_linked_session(app: &mut PolygramApp, published: &Published, link: &sessions::SessionLink) {
    if link.target_id == model::AGENT_ROOT_ID {
        app.selected_objects.clear();
        app.sidebar.select_poly();
    } else {
        app.selected_objects = vec![link.target_id.clone()];
        app.sidebar.select_target(link.target_id.clone());
        app.focus_object(link.target_id.clone());
        app.sidebar.expanded.extend(model::ancestor_ids(
            &published.geometry.objects,
            &link.target_id,
        ));
    }
    app.sidebar.view_session(&link.target_id, &link.session_id);
}

fn render_forward_picker(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some((source_id, message_index)) = app.sidebar.forward_message.clone() else {
        return;
    };
    let targets = app.allowed_message_targets(&source_id);
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut selected = None;
    egui::Modal::new(egui::Id::unique("forward_message_window"))
        .backdrop_color(egui::Color32::from_black_alpha(
            polygram_canvas::modal::MODAL_OVERLAY_ALPHA,
        ))
        .frame(polygram_canvas::modal::modal_frame())
        .show(ctx, |ui| {
            ui.set_min_size(egui::vec2(440.0, 220.0));
            ui.set_max_size(egui::vec2(520.0, 440.0));
            if polygram_canvas::modal::header(
                ui,
                "Передать сообщение",
                "Только разрешённые иерархией и связями получатели",
                None,
            ) {
                close = true;
            }
            if targets.is_empty() {
                ui.label("Нет разрешённых получателей для этого узла.");
            } else {
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for target in &targets {
                            if ui
                                .button(format!("{} #{}", target.name, target.id))
                                .clicked()
                            {
                                selected = Some(target.id.clone());
                            }
                        }
                    });
            }
            if polygram_canvas::modal::footer(ui) {
                close = true;
            }
        });
    if let Some(target_id) = selected {
        if let Err(error) = app.forward_message_to(&source_id, message_index, &target_id) {
            app.append_agent_chat(
                &source_id,
                format!("Не удалось передать сообщение: {error}"),
                "forward-error",
                Vec::new(),
            );
            persistence::save_now(app);
        }
    }
    if close {
        app.sidebar.forward_message = None;
    }
}

/// Синхронизировать выбор и удалить ссылки на исчезнувшие объекты после restore/удаления.
fn sync_with_live_map(app: &mut PolygramApp, published: &Published) {
    let live_objects: BTreeSet<&str> = published
        .geometry
        .objects
        .iter()
        .filter(|object| matches!(object.kind, NodeKind::Department | NodeKind::Process))
        .map(|object| object.id.as_str())
        .collect();

    if app.production.retain_live(&live_objects) {
        persistence::save_now(app);
    }
    app.sidebar
        .expanded
        .retain(|id| model::is_root_id(id) || live_objects.contains(id.as_str()));
    app.sidebar
        .chats
        .retain(|id, _| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .sessions
        .retain(|id, _| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .viewed_sessions
        .retain(|id, _| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .node_configs
        .retain(|id, _| live_objects.contains(id.as_str()));
    app.sidebar
        .todos
        .retain(|id, _| model::is_root_id(id) || live_objects.contains(id.as_str()));
    if app
        .sidebar
        .todo_target
        .as_deref()
        .is_some_and(|id| !model::is_root_id(id) && !live_objects.contains(id))
    {
        app.sidebar.todo_target = None;
    }
    if app
        .sidebar
        .outgoing_target
        .as_deref()
        .is_some_and(|id| !live_objects.contains(id))
    {
        app.sidebar.outgoing_target = None;
    }
    if app
        .sidebar
        .result_report
        .as_ref()
        .is_some_and(|report| !live_objects.contains(report.process_id.as_str()))
    {
        app.sidebar.result_report = None;
    }
    if app.sidebar.branch_draft.as_ref().is_some_and(|draft| {
        !model::is_root_id(&draft.target_id) && !live_objects.contains(draft.target_id.as_str())
    }) {
        app.sidebar.branch_draft = None;
    }
    if app
        .sidebar
        .settings_target
        .as_deref()
        .is_some_and(|id| !model::is_root_id(id) && !live_objects.contains(id))
    {
        app.sidebar.close_settings();
    }
    if app
        .sidebar
        .selected_tree
        .as_deref()
        .is_some_and(|id| !model::is_root_id(id) && !live_objects.contains(id))
    {
        app.sidebar.select_poly();
    }
    if app.sidebar.selected_tree.is_none() {
        app.sidebar.select_poly();
    }

    if let Some(object_id) = app
        .selected_objects
        .iter()
        .find(|id| live_objects.contains(id.as_str()))
        .cloned()
    {
        app.sidebar.select_target(object_id.clone());
        app.sidebar
            .expanded
            .extend(model::ancestor_ids(&published.geometry.objects, &object_id));
    }
}

#[cfg(test)]
mod tests;

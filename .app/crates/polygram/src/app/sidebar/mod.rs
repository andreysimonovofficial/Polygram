//! Единый Sidebar: древо карты, чат выбранной цели и голосовая Поли.

pub(crate) mod attach;
pub(crate) use attach::Attach;
pub(crate) use notes_view::row as note_row;
pub(crate) mod branch;
pub(crate) mod catalog;
mod chat;
mod chat_image;
mod composer;
pub(crate) mod day;
mod evidence;
pub(crate) mod markdown;
pub(crate) mod meeting;
mod mention;
pub(crate) mod model;
pub(crate) mod note_dates;
mod note_editor;
pub(crate) mod note_files;
pub(crate) mod note_history;
pub(crate) mod note_mention;
pub(crate) mod note_orders;
mod note_text;
pub(crate) mod notes;
pub(crate) mod notes_screen;
mod notes_view;
mod process;
pub(crate) mod result_card;
pub(crate) mod result_report;
mod session_panel;
pub(crate) mod sessions;
mod settings;
pub(crate) mod state;
pub(crate) mod style;
pub(crate) mod text;
mod tree;
pub(crate) mod usage_panel;
mod waiting;

use std::collections::BTreeSet;
use std::time::Duration;

use polygram_core::{runtime::Published, Command, NodeKind, Scope};

pub use settings::render as render_settings;
pub(crate) use settings::render_poly_settings;
pub use state::{SidebarSnapshot, SidebarState};

use crate::app::{persistence, runs::RunControl, PolygramApp};

mod forward;
use forward::*;
mod live_map;
mod note_links;
use live_map::*;

/// Нарисовать панели до CentralPanel, сохранив холст рабочим центром справа.
pub fn render(app: &mut PolygramApp, ui: &mut egui::Ui, published: &Published) {
    let ctx = ui.ctx().clone();
    sync_with_live_map(app, published);
    app.refresh_catalog(published);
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
        if action.kind == model::SidebarNodeKind::Waiting {
            app.open_next_waiting();
        } else {
            app.select_node(&action.object_id);
        }
    }

    note_history::render(app, &ctx);
    attach::render(app, &ctx);
    if notes_screen::show(app, ui) {
        app.serve_notes(&ctx, model::USER_ROOT_ID);
        return;
    }
    if meeting::show(app, ui) {
        return;
    }
    if app.sidebar.selected_tree.as_deref() == Some(model::USER_ROOT_ID) {
        let target = model::SidebarTarget::user(&app.sidebar.user_name);
        let recipients = app.allowed_message_targets(&target.id);
        let action = process::show_user(ui, &mut app.sidebar, &recipients);
        for widget_action in action.widget_actions {
            app.execute_chat_action(widget_action);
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
        app.serve_notes(&ctx, model::USER_ROOT_ID);
        return;
    }
    let mut target = model::SidebarTarget::resolve(
        &published.geometry.objects,
        app.sidebar.selected_tree.as_deref(),
    );
    if target.kind == model::SidebarTargetKind::Poly {
        target.description.clone_from(&app.sidebar.poly_description);
        app.refresh_guide();
    }
    if let Some(text) = app.voice.take_dictated(&target.id) {
        composer::insert_dictated(&ctx, &mut app.sidebar, &target.id, &text);
    }
    composer::show_dictated(
        &ctx,
        &mut app.sidebar,
        &target.id,
        app.voice.dictated_so_far(&target.id),
    );
    if app.voice.dictating() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    if std::mem::take(&mut app.sidebar.focus_composer) {
        ctx.memory_mut(|memory| memory.request_focus(composer::input_id(&target.id)));
    }
    let voice_data = app.voice.panel_data(&target.id, app.calls_off(&target.id));
    let supervisor_children = if target.kind == model::SidebarTargetKind::Department {
        app.supervisor_children(&target.id)
    } else {
        Vec::new()
    };
    let recipients = app.allowed_message_targets(&target.id);
    let shown = app
        .sidebar
        .shown_session(&target.id)
        .map(|session| session.id.clone())
        .unwrap_or_default();
    let claude_activity = app.claude.activity(&target.id, &shown);
    let waits_for_server = app.claude.waits_for_server(&target.id, &shown);
    let target_text_active = claude_activity.is_some() || app.voice.text_target_active(&target.id);
    let partial_answer = app
        .claude
        .partial_answer(&target.id, &shown)
        .or_else(|| app.voice.partial_answer(&target.id));
    if target_text_active {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    let paused = app.is_object_paused(&target.id);
    let run_line = app.run_line(&target.id);
    let meter = usage_panel::Meter {
        live: app.claude.live_usage(&target.id, &shown),
        left: app.budget(&target.id),
        day: app.spent_today(),
        plan_limit: app.claude.plan_limit(),
    };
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
        run_line.as_ref(),
        &meter,
    );
    let writes_to_model = !app.sidebar.composer.trim().is_empty()
        && !app.sidebar.chat_entity(&target).is_person()
        && !app.sidebar.node_config(&target.id).claude.enabled;
    if writes_to_model {
        app.voice.prepare_text_helper();
    }
    if let Some(link) = action.open_session {
        app.open_session(&link);
    }
    for widget_action in action.widget_actions {
        app.execute_chat_action(widget_action);
    }
    if action.pause {
        let (Ok(text) | Err(text)) = app.control_run(&target.id, RunControl::PauseToggle);
        app.append_agent_chat(&target.id, text, "pause", Vec::new());
    }
    match action.usage {
        Some(usage_panel::Press::Limit) => {
            app.open_settings(super::settings_window::Section::Agents)
        }
        Some(usage_panel::Press::NewSession) => app.sidebar.start_session(&target.id),
        None => {}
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
    app.serve_notes(&ctx, &target.id);
}

/// Описание Отдела и Процесса принадлежит Engine, описание Поли — Sidebar: на карте её нет.
fn save_description(app: &mut PolygramApp, object_id: String, description: String) {
    if object_id == model::AGENT_ROOT_ID {
        app.sidebar.poly_description = description;
        persistence::save_now(app);
        return;
    }
    let before = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == object_id)
        .map(|object| object.description.clone())
        .unwrap_or_default();
    app.person_described(&before, &description);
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
impl PolygramApp {
    pub(crate) fn open_session(&mut self, link: &sessions::SessionLink) {
        self.select_node(&link.target_id);
        self.sidebar.set_tab(&link.target_id, state::Tab::Chat);
        self.sidebar.view_session(&link.target_id, &link.session_id);
    }

    /// Номера показателей и список того, что можно отметить в заметке, следуют за картой.
    fn refresh_catalog(&mut self, published: &Published) {
        let user = model::user_display_name(&self.sidebar.user_name).to_owned();
        if !std::mem::take(&mut self.sidebar.catalog_stale)
            && self.sidebar.catalog.is_fresh(published.rev, &user)
        {
            return;
        }
        let numbered = catalog::number_metrics(published, &mut self.sidebar.metric_ids);
        // Номер удалённого узла новому не достаётся: иначе он получил бы чужие привязки, чат и историю.
        let past = self
            .engine
            .command_journal()
            .iter()
            .filter_map(|command| match command {
                polygram_core::Command::AddObject { id, .. } => id.clone(),
                _ => None,
            });
        polygram_core::id_allocator::reserve(
            self.sidebar
                .metric_ids
                .values()
                .cloned()
                .chain(past)
                .collect(),
        );
        let fresh = catalog::Catalog::new(
            published,
            self.engine.hierarchy(),
            &self.sidebar.metric_ids,
            &user,
        );
        let renamed = fresh.renamed(&self.sidebar.catalog);
        let was_empty = self.sidebar.catalog.targets().is_empty();
        self.sidebar.catalog = std::sync::Arc::new(fresh);
        for (id, name) in renamed {
            self.sidebar.notes.rename_mentions(&id, &name);
        }
        if was_empty {
            let stale: Vec<(String, String)> = self
                .sidebar
                .notes
                .marked()
                .keys()
                .filter_map(|mark| {
                    let target = self.sidebar.catalog.get(mark)?;
                    Some((target.id.clone(), target.name.clone()))
                })
                .collect();
            for (id, name) in stale {
                self.sidebar.notes.rename_mentions(&id, &name);
            }
        }
        if numbered {
            persistence::save_now(self);
        }
    }

    /// Видимый номер показателя, который стоит у Процесса.
    pub(crate) fn metric_code(&self, object: &str, entry: &str) -> Option<String> {
        let object = self
            .canvas
            .objects
            .iter()
            .find(|known| known.id == object)?;
        let entry = object
            .requests
            .iter()
            .chain(&object.results)
            .find(|known| known.name == entry)?;
        let hierarchy = self.engine.hierarchy();
        let definition = hierarchy.metric_def(
            hierarchy
                .object_metric(polygram_core::EntryIx(entry.ix))
                .metric_def,
        );
        self.sidebar.metric_ids.get(&definition.ext_id).cloned()
    }

    /// Выбирает узел так же, как нажатие в древе.
    pub(crate) fn select_node(&mut self, id: &str) {
        if id == model::USER_ROOT_ID {
            self.selected_objects.clear();
            self.sidebar.select_user();
        } else if id == model::AGENT_ROOT_ID {
            self.selected_objects.clear();
            self.sidebar.select_poly();
        } else if model::is_screen_id(id) || self.sidebar.meetings.contains_key(id) {
            self.selected_objects.clear();
            self.sidebar.select_target(id.to_owned());
        } else {
            self.selected_objects = vec![id.to_owned()];
            self.sidebar.select_target(id.to_owned());
            self.focus_object(id.to_owned());
            self.sidebar
                .expanded
                .extend(model::ancestor_ids(&self.canvas.objects, id));
        }
    }
}

#[cfg(test)]
mod tests;

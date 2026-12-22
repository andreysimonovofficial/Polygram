//! Единый Sidebar: древо карты, чат выбранной цели и голосовая Поли.

mod chat;
mod chat_image;
mod evidence;
mod execution;
pub(crate) mod model;
mod process;
mod session_panel;
pub(crate) mod sessions;
mod settings;
pub(crate) mod state;
pub(crate) mod style;
pub(crate) mod text;
mod tree;

use std::collections::BTreeSet;
use std::time::Duration;

use polygram_core::{runtime::Published, Command, NodeKind, Scope};

pub use settings::render as render_settings;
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
        if action.kind == model::SidebarNodeKind::Agent {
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

    let mut target = model::SidebarTarget::resolve(
        &published.geometry.objects,
        app.sidebar.selected_tree.as_deref(),
    );
    if target.kind == model::SidebarTargetKind::Poly {
        target.description.clone_from(&app.sidebar.poly_description);
    }
    let voice_data = app.voice.panel_data();
    let log_lines = selected_log_lines(app, &target, &voice_data);
    let supervisor_children = if target.kind == model::SidebarTargetKind::Department {
        app.supervisor_children(&target.id)
    } else {
        Vec::new()
    };
    let target_text_active = app.voice.text_target_active(&target.id);
    let paused = app.is_object_paused(&target.id);
    let action = process::show(
        ui,
        &mut app.sidebar,
        &target,
        &log_lines,
        &voice_data,
        &supervisor_children,
        target_text_active,
        paused,
    );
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
    if let Some(child_id) = action.write_to_child {
        app.sidebar.outgoing_target = Some(child_id);
    }
    if action.clear_outgoing {
        app.sidebar.outgoing_target = None;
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
    if action.talk {
        app.sidebar.select_poly();
        app.selected_objects.clear();
        app.toggle_gemini_live();
    }
    render_forward_picker(app, &ctx);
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
        .retain(|id| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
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
        .settings_target
        .as_deref()
        .is_some_and(|id| id != model::AGENT_ROOT_ID && !live_objects.contains(id))
    {
        app.sidebar.close_settings();
    }
    if app
        .sidebar
        .selected_tree
        .as_deref()
        .is_some_and(|id| id != model::AGENT_ROOT_ID && !live_objects.contains(id))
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

fn selected_log_lines(
    app: &PolygramApp,
    target: &model::SidebarTarget,
    voice_data: &crate::app::voice::VoicePanelData,
) -> Vec<execution::ExecutionLine> {
    if target.kind == model::SidebarTargetKind::Poly {
        return voice_data
            .working
            .then(|| execution::ExecutionLine {
                time: "сейчас".to_owned(),
                message: voice_data.status_title.clone(),
            })
            .into_iter()
            .collect();
    }
    let mut lines: Vec<_> = app
        .log_state
        .entries
        .iter()
        .filter(|entry| entry.target.as_deref() == Some(target.id.as_str()))
        .rev()
        .take(4)
        .map(|entry| execution::ExecutionLine {
            time: entry.ts.chars().take(8).collect(),
            message: entry.message.clone(),
        })
        .collect();
    lines.reverse();
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add_test_objects(app: &mut PolygramApp) {
        for command in [
            polygram_core::Command::AddObject {
                id: Some("1".to_owned()),
                name: "Предприятие «Альфа»".to_owned(),
                kind: NodeKind::Department,
                author: None,
                at: Some([0, 0]),
                parent: None,
                direction: None,
                icon: None,
                description: None,
            },
            polygram_core::Command::AddObject {
                id: Some("205".to_owned()),
                name: "Рубка леса".to_owned(),
                kind: NodeKind::Process,
                author: None,
                at: Some([20, 0]),
                parent: Some("1".to_owned()),
                direction: None,
                icon: None,
                description: None,
            },
        ] {
            app.apply_cmd(command);
        }
    }

    fn run_frame(
        app: &mut PolygramApp,
        context: &egui::Context,
        input: egui::RawInput,
    ) -> egui::FullOutput {
        app.sidebar.pinned = true;
        context.run_ui(input, |ctx| {
            polygram_canvas::register_inter_fonts(ctx);
            egui_extras::loaders::install_image_loaders(ctx);
            let published = app.published();
            egui::CentralPanel::default().show(ctx, |ui| render(app, ui, &published));
            settings::render(app, ctx, &published);
        })
    }

    fn input() -> egui::RawInput {
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        ));
        input
    }

    fn rendered_text(output: &egui::FullOutput) -> String {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn poly_is_default_chat_and_legacy_window_is_absent() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_poly_default");
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut output = run_frame(&mut app, &context, input());
        let text = rendered_text(&output);
        for expected in ["ЧАТ С ПОЛИ", "Разговор", "Отправить"] {
            assert!(text.contains(expected), "missing rendered text: {expected}");
        }
        assert!(!text.contains("Выключена"));
        assert!(!text.contains("Агент #"));
        assert!(context
            .memory(|memory| memory.area_rect(egui::Id::unique("voice_control_window")))
            .is_none());
        output.textures_delta.clear();
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove Poly Sidebar test directory");
    }

    #[test]
    fn renders_selected_process_without_permanent_execution_sections() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_process_target");
        add_test_objects(&mut app);
        app.selected_objects = vec!["205".to_owned()];
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut output = run_frame(&mut app, &context, input());
        let text = rendered_text(&output);
        for expected in ["Рубка леса", "ОПИСАНИЕ", "ЧАТ С АГЕНТОМ", "Разговор"]
        {
            assert!(text.contains(expected), "missing rendered text: {expected}");
        }
        assert!(!text.contains("Доказательство выполнения"));
        assert!(!text.contains("Агент #205"));
        output.textures_delta.clear();
        assert_eq!(app.sidebar.selected_tree.as_deref(), Some("205"));
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove Process Sidebar test directory");
    }

    #[test]
    fn execution_and_evidence_appear_only_during_agent_activity() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_agent_activity");
        add_test_objects(&mut app);
        app.selected_objects = vec!["205".to_owned()];
        app.sidebar.composer = "Выполни шаг".to_owned();
        assert!(app.sidebar.send_message("205", "Рубка леса"));
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut output = run_frame(&mut app, &context, input());
        let active_text = rendered_text(&output);
        assert!(active_text.contains("Выполнение"));
        assert!(active_text.contains("Доказательство выполнения"));
        assert!(active_text.contains("Доказательство появится"));
        output.textures_delta.clear();

        std::thread::sleep(Duration::from_millis(260));
        let mut output = run_frame(&mut app, &context, input());
        let idle_text = rendered_text(&output);
        assert!(!idle_text.contains("Доказательство выполнения"));
        assert!(!app.sidebar.agent_is_active("205"));
        output.textures_delta.clear();
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove activity Sidebar test directory");
    }

    #[test]
    fn department_and_poly_have_distinct_settings_titles() {
        let objects = [polygram_core::ObjectGeom {
            ix: 0,
            id: "1".to_owned(),
            name: "Альфа".to_owned(),
            kind: NodeKind::Department,
            rect: polygram_core::layout::Rect::new(0, 0, 1, 1),
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: None,
            icon: String::new(),
            description: String::new(),
        }];
        let department = model::SidebarTarget::resolve(&objects, Some("1"));
        assert_eq!(department.chat_title(), "ЧАТ С ОТДЕЛОМ");
        assert_eq!(department.settings_title(), "Настройки Отдела");
        assert_eq!(
            model::SidebarTarget::poly().settings_title(),
            "Настройки Поли"
        );
    }

    #[test]
    fn sidebar_reads_canonical_description_from_engine() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_engine_description");
        add_test_objects(&mut app);
        app.engine
            .apply(
                Scope::Root,
                Command::SetObjectDescription {
                    object: "205".to_owned(),
                    description: "Каноническое описание Процесса".to_owned(),
                },
            )
            .expect("set canonical description");
        app.selected_objects = vec!["205".to_owned()];
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut output = run_frame(&mut app, &context, input());
        let text = rendered_text(&output);
        assert!(
            text.contains("Каноническое описание Процесса"),
            "text={text}"
        );
        output.textures_delta.clear();
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove canonical description test directory");
    }

    #[test]
    fn deleted_target_returns_to_poly_chat() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_deleted_target");
        add_test_objects(&mut app);
        app.selected_objects = vec!["205".to_owned()];
        let published = app.published();
        sync_with_live_map(&mut app, &published);
        assert_eq!(app.sidebar.selected_tree.as_deref(), Some("205"));

        app.apply_cmd(polygram_core::Command::RemoveObject {
            object: "205".to_owned(),
        });
        let published = app.published();
        sync_with_live_map(&mut app, &published);
        assert_eq!(
            app.sidebar.selected_tree.as_deref(),
            Some(model::AGENT_ROOT_ID)
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove deleted target test directory");
    }

    #[test]
    fn department_chat_shows_supervisor_children() {
        let (mut app, directory) =
            crate::app::test_support::test_app("sidebar_supervisor_children");
        add_test_objects(&mut app);
        app.selected_objects = vec!["1".to_owned()];
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut output = run_frame(&mut app, &context, input());
        let text = rendered_text(&output);
        for expected in ["ДЕТИ ОТДЕЛА", "Рубка леса", "Нет показателей", "Написать"]
        {
            assert!(text.contains(expected), "missing {expected}: {text}");
        }
        output.textures_delta.clear();
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove supervisor Sidebar test directory");
    }

    #[test]
    fn human_chat_waits_and_offers_manual_reply() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_human_chat");
        add_test_objects(&mut app);
        app.sidebar.set_node_config(
            "205",
            state::NodeAgentConfig {
                entity: state::NodeEntityKind::Human,
                model: String::new(),
            },
        );
        app.sidebar.append_message_once(
            "205",
            state::MessageRole::User,
            "Нужен человек".to_owned(),
            "human-request".to_owned(),
        );
        app.selected_objects = vec!["205".to_owned()];
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut output = run_frame(&mut app, &context, input());
        let text = rendered_text(&output);
        for expected in ["ЧЕЛОВЕК", "Ожидает ответа человека", "Ответ человека"]
        {
            assert!(text.contains(expected), "missing {expected}: {text}");
        }
        output.textures_delta.clear();
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove human Sidebar test directory");
    }

    #[test]
    fn process_settings_are_empty_and_escape_closes_modal() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_process_settings");
        add_test_objects(&mut app);
        app.selected_objects = vec!["205".to_owned()];
        app.sidebar.open_settings("205".to_owned());
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut first_output = run_frame(&mut app, &context, input());
        first_output.textures_delta.clear();
        let mut output = run_frame(&mut app, &context, input());
        let text = rendered_text(&output);
        assert!(text.contains("Настройки Процесса"), "text={text}");
        assert!(!text.contains("GEMINI_API_KEY"), "text={text}");
        for expected in [
            "Сущность и модель",
            "Агент",
            "Собственная модель",
            "Используется модель по умолчанию приложения",
        ] {
            assert!(text.contains(expected), "missing {expected}: {text}");
        }
        assert!(text.contains("Готово"), "text={text}");
        output.textures_delta.clear();

        let mut escape = input();
        escape.events = vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }];
        let mut output = run_frame(&mut app, &context, escape);
        output.textures_delta.clear();
        assert_eq!(app.sidebar.settings_target, None);
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove Process settings test directory");
    }

    #[test]
    fn poly_settings_use_branded_modal_and_contain_gemini_key() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_poly_settings");
        app.sidebar.open_settings(model::AGENT_ROOT_ID.to_owned());
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut first_output = run_frame(&mut app, &context, input());
        first_output.textures_delta.clear();
        let mut settled_input = input();
        settled_input.time = Some(10.0);
        let mut output = run_frame(&mut app, &context, settled_input);
        let text = rendered_text(&output);
        assert!(
            text.contains("Настройки Поли"),
            "target={:?}, text={text}",
            app.sidebar.settings_target
        );
        assert!(text.contains("GEMINI_API_KEY"), "text={text}");
        for expected in [
            "Модели по способностям",
            "Текст",
            "Изображения",
            "Видео",
            "Голос",
        ] {
            assert!(text.contains(expected), "missing {expected}: text={text}");
        }
        assert!(text.contains("Готово"), "text={text}");
        let has_fullscreen_backdrop = output.shapes.iter().any(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) => {
                rect.fill
                    == egui::Color32::from_black_alpha(polygram_canvas::modal::MODAL_OVERLAY_ALPHA)
                    && rect.rect.contains(egui::pos2(20.0, 780.0))
                    && rect.rect.contains(egui::pos2(1260.0, 20.0))
            }
            _ => false,
        });
        let backdrop_rects: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.rect.width() * rect.rect.height() > 100_000.0 => {
                    Some(format!(
                        "{:?} fill={:?} clip={:?}",
                        rect.rect, rect.fill, clipped.clip_rect
                    ))
                }
                _ => None,
            })
            .collect();
        assert!(
            has_fullscreen_backdrop,
            "missing fullscreen modal backdrop: {backdrop_rects:?}"
        );
        output.textures_delta.clear();
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove Poly settings test directory");
    }

    fn text_top(output: &egui::FullOutput, label: &str) -> Option<f32> {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos.y),
                _ => None,
            })
    }

    fn frame_text(app: &mut PolygramApp, context: &egui::Context, input: egui::RawInput) -> String {
        let mut output = run_frame(app, context, input);
        let text = rendered_text(&output);
        output.textures_delta.clear();
        text
    }

    #[test]
    fn every_chat_shows_the_sessions_bar_and_the_description_field() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_every_chat");
        add_test_objects(&mut app);
        app.apply_cmd(Command::AddObject {
            id: Some("901".to_owned()),
            name: "Пустой отдел".to_owned(),
            kind: NodeKind::Department,
            author: None,
            at: None,
            parent: None,
            direction: None,
            icon: None,
            description: None,
        });
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        for (target, hint) in [
            (model::AGENT_ROOT_ID, "Добавьте краткое описание Поли."),
            ("901", "Добавьте краткое описание Отдела."),
            ("205", "Добавьте краткое описание Процесса."),
        ] {
            app.selected_objects = if target == model::AGENT_ROOT_ID {
                Vec::new()
            } else {
                vec![target.to_owned()]
            };
            app.sidebar.select_target(target.to_owned());
            for list_open in [false, true] {
                app.sidebar.session_list_open = list_open;
                let text = frame_text(&mut app, &context, input());
                assert!(text.contains("ОПИСАНИЕ"), "{target}: {text}");
                assert!(text.contains(hint), "{target}: {text}");
                assert!(text.contains("Сессий пока нет"), "{target}: {text}");
                assert_eq!(text.contains("Сессии: 0"), !list_open, "{target}: {text}");
            }
        }
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove every chat directory");
    }

    #[test]
    fn poly_description_is_saved_with_the_map_and_shown_in_her_chat() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_poly_description");
        assert!(app.sidebar.poly_description.is_empty());
        super::save_description(
            &mut app,
            model::AGENT_ROOT_ID.to_owned(),
            "Говори о кристаллах".to_owned(),
        );
        app.sidebar.select_poly();
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let text = frame_text(&mut app, &context, input());
        assert!(text.contains("Говори о кристаллах"), "{text}");

        let json = serde_json::to_string(&app.sidebar.snapshot()).expect("snapshot JSON");
        let mut restored = super::SidebarState::default();
        restored.restore(serde_json::from_str(&json).expect("snapshot"));
        assert_eq!(restored.poly_description, "Говори о кристаллах");
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove poly description directory");
    }

    #[test]
    fn new_session_button_is_shown_only_for_poly() {
        use super::state::MessageRole;

        let (mut app, directory) = crate::app::test_support::test_app("sidebar_new_session");
        add_test_objects(&mut app);
        for target in ["agent-poly", "205"] {
            app.sidebar.append_message_once(
                target,
                MessageRole::User,
                "Запрос".to_owned(),
                format!("ask-{target}"),
            );
        }
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        app.sidebar.select_poly();
        let text = frame_text(&mut app, &context, input());
        assert!(text.contains("Новая сессия"), "{text}");
        app.selected_objects = vec!["205".to_owned()];
        app.sidebar.select_target("205".to_owned());
        let text = frame_text(&mut app, &context, input());
        assert!(
            text.contains("Сессии: 1") && !text.contains("Новая сессия"),
            "{text}"
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove new session directory");
    }

    #[test]
    fn sessions_and_archive_live_inside_the_chat_and_not_in_the_tree() {
        use super::{sessions::SessionStatus, state::MessageRole};

        let (mut app, directory) = crate::app::test_support::test_app("sidebar_sessions");
        add_test_objects(&mut app);
        app.selected_objects = vec!["205".to_owned()];
        for (index, title) in ["Осмотр", "Расчёт"].into_iter().enumerate() {
            let event = format!("ask-{index}");
            app.sidebar.append_message_once(
                "205",
                MessageRole::User,
                title.to_owned(),
                event.clone(),
            );
            let id = app.sidebar.session_of_event("205", &event).unwrap();
            app.sidebar.complete_session(
                "205",
                &id,
                format!("Итог {title}"),
                format!("answer-{index}"),
                Vec::new(),
                SessionStatus::Done,
            );
        }
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let text = frame_text(&mut app, &context, input());
        assert!(
            text.contains("Итог Расчёт") && text.contains("Сессии: 2"),
            "{text}"
        );
        assert!(
            !text.contains("Осмотр"),
            "видна только открытая сессия: {text}"
        );

        app.sidebar.session_list_open = true;
        let text = frame_text(&mut app, &context, input());
        assert!(
            text.contains("Архив: 1") && !text.contains("Осмотр"),
            "{text}"
        );

        app.sidebar.session_query = "осмо".to_owned();
        let mut text = String::new();
        let mut offset = f32::MAX;
        // Раскрытие архива анимируется, поэтому нужны несколько кадров.
        for frame in 0..30 {
            let mut raw = input();
            raw.time = Some(1.0 + f64::from(frame) * 0.1);
            let mut output = run_frame(&mut app, &context, raw);
            text = rendered_text(&output);
            let top = |label: &str| text_top(&output, label);
            if let (Some(archive), Some(restore)) = (top("Архив: 1"), top("Вернуть")) {
                offset = restore - archive;
            }
            output.textures_delta.clear();
        }
        assert!(
            text.contains("Осмотр") && text.contains("Вернуть"),
            "{text}"
        );
        assert!(
            offset > 0.0 && offset < 60.0,
            "строка архива сразу под заголовком: {offset}"
        );

        let first = app.sidebar.chat_sessions("205")[0].id.clone();
        app.sidebar.view_session("205", &first);
        let text = frame_text(&mut app, &context, input());
        assert!(
            text.contains("Итог Осмотр") && !text.contains("Итог Расчёт"),
            "{text}"
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove sessions Sidebar test directory");
    }

    #[test]
    fn session_colors_follow_the_status_priority() {
        use super::{session_panel::status_view, sessions::SessionStatus};

        let theme = polygram_canvas::Theme::dark();
        let running = Some(("В процессе", theme.status_running));
        let paused_view = Some(("На паузе", theme.text_dim));
        let waiting = Some(("Ожидает", theme.status_deficit));
        let error = Some(("Ошибка", theme.status_deficit));
        for (status, paused, expected) in [
            (SessionStatus::Running, false, running),
            (SessionStatus::Running, true, paused_view),
            (SessionStatus::AwaitingHuman, false, waiting),
            (SessionStatus::AwaitingHuman, true, paused_view),
            (SessionStatus::Error, false, error),
            (SessionStatus::Error, true, error),
            (SessionStatus::Done, false, None),
            (SessionStatus::Done, true, None),
        ] {
            assert_eq!(status_view(status, paused), expected, "{status:?} {paused}");
        }
    }
}

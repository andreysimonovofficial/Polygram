//! Единый Sidebar: древо карты, чат выбранной цели и голосовая Поли.

mod chat;
mod chat_image;
mod evidence;
mod execution;
pub(crate) mod model;
mod process;
mod settings;
pub(crate) mod state;
pub(crate) mod style;
pub(crate) mod text;
mod tree;

use std::collections::BTreeSet;
use std::time::Duration;

use polygram_core::{Command, NodeKind, Scope, runtime::Published};

pub use settings::render as render_settings;
pub use state::{SidebarSnapshot, SidebarState};

use crate::app::{PolygramApp, persistence, production::ProductionControl};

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
            app.sidebar.expanded.extend(model::ancestor_ids(
                &published.geometry.objects,
                &action.object_id,
            ));
        }
    }

    let target = model::SidebarTarget::resolve(
        &published.geometry.objects,
        app.sidebar.selected_tree.as_deref(),
    );
    let voice_data = app.voice.panel_data();
    let log_lines = selected_log_lines(app, &target, &voice_data);
    let action = process::show(ui, &mut app.sidebar, &target, &log_lines, &voice_data);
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
    if action.send {
        app.submit_sidebar_text(&target);
    }
    if let Some((object_id, description)) = action.description_save {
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
    if action.talk {
        app.sidebar.select_poly();
        app.selected_objects.clear();
        app.toggle_gemini_live();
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
            },
            polygram_core::Command::AddObject {
                id: Some("205".to_owned()),
                name: "Рубка леса".to_owned(),
                kind: NodeKind::Process,
                author: None,
                at: Some([20, 0]),
                parent: Some("1".to_owned()),
                direction: None,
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
        assert!(
            context
                .memory(|memory| memory.area_rect(egui::Id::unique("voice_control_window")))
                .is_none()
        );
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
}

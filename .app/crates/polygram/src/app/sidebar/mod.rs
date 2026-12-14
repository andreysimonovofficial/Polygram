//! Единый Sidebar рабочего пространства: древо карты и панель выбранного Процесса.

mod chat;
mod execution;
mod model;
mod process;
mod state;
mod style;
mod text;
mod tree;

use std::collections::BTreeSet;
use std::time::Duration;

use polygram_core::{runtime::Published, NodeKind, StatusCode};

pub use state::{SidebarSnapshot, SidebarState};

use crate::app::PolygramApp;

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

    if let Some(action) = tree::show(ui, &mut app.sidebar, &published.geometry.objects) {
        app.selected_objects = vec![action.object_id.clone()];
        app.highlighted_metric = None;
        app.selected_container = None;
        if action.process_selected {
            app.sidebar.select_process(action.object_id.clone());
            app.sidebar.expanded.extend(model::ancestor_ids(
                &published.geometry.objects,
                &action.object_id,
            ));
        }
    }

    let log_lines = selected_log_lines(app);
    let request_satisfied = app
        .sidebar
        .selected_process
        .as_deref()
        .and_then(|id| {
            published
                .geometry
                .objects
                .iter()
                .find(|object| object.id == id)
        })
        .is_some_and(|object| request_is_satisfied(object, published));
    process::show(
        ui,
        &mut app.sidebar,
        published,
        &log_lines,
        request_satisfied,
    );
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
    let live_processes: BTreeSet<&str> = published
        .geometry
        .objects
        .iter()
        .filter(|object| object.kind == NodeKind::Process)
        .map(|object| object.id.as_str())
        .collect();

    app.sidebar
        .expanded
        .retain(|id| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .descriptions
        .retain(|id, _| live_processes.contains(id.as_str()));
    app.sidebar
        .chats
        .retain(|id, _| live_processes.contains(id.as_str()));
    if app
        .sidebar
        .selected_tree
        .as_deref()
        .is_some_and(|id| id != model::AGENT_ROOT_ID && !live_objects.contains(id))
    {
        app.sidebar.selected_tree = None;
    }
    if app
        .sidebar
        .selected_process
        .as_deref()
        .is_some_and(|id| !live_processes.contains(id))
    {
        app.sidebar.selected_process = None;
        app.sidebar.editing_description = false;
        app.sidebar.description_input.clear();
    }

    if let Some(process_id) = app
        .selected_objects
        .iter()
        .find(|id| live_processes.contains(id.as_str()))
        .cloned()
    {
        if app.sidebar.selected_process.as_deref() != Some(process_id.as_str()) {
            app.sidebar.select_process(process_id.clone());
        }
        app.sidebar.expanded.extend(model::ancestor_ids(
            &published.geometry.objects,
            &process_id,
        ));
    } else if app.sidebar.selected_process.is_none() {
        if let Some(first) = published
            .geometry
            .objects
            .iter()
            .find(|object| object.kind == NodeKind::Process)
        {
            app.sidebar.select_process(first.id.clone());
            app.sidebar.selected_tree = Some(first.id.clone());
            app.sidebar
                .expanded
                .extend(model::ancestor_ids(&published.geometry.objects, &first.id));
        }
    }
}

fn selected_log_lines(app: &PolygramApp) -> Vec<execution::ExecutionLine> {
    let Some(process_id) = app.sidebar.selected_process.as_deref() else {
        return Vec::new();
    };
    let mut lines: Vec<_> = app
        .log_state
        .entries
        .iter()
        .filter(|entry| entry.target.as_deref() == Some(process_id))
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

/// Запрос считается удовлетворённым только по реальным статусам его записей.
fn request_is_satisfied(object: &polygram_core::ObjectGeom, published: &Published) -> bool {
    object.requests.iter().all(|entry| {
        matches!(
            published.dynamic.status.get(entry.ix as usize),
            Some(StatusCode::Ok | StatusCode::Surplus)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_core::layout::Rect;

    fn process(id: &str, entry_ix: u32) -> polygram_core::ObjectGeom {
        polygram_core::ObjectGeom {
            ix: 0,
            id: id.to_owned(),
            name: "Процесс".to_owned(),
            kind: NodeKind::Process,
            rect: Rect::new(0, 0, 1, 1),
            direction: None,
            requests: vec![polygram_core::geometry::EntryGeom {
                ix: entry_ix,
                name: "condition".to_owned(),
                title: "Условие".to_owned(),
                value: polygram_core::MetricValue::Binary(true),
                supplied: polygram_core::MetricValue::Binary(true),
                unit: String::new(),
            }],
            results: Vec::new(),
            parent: None,
            icon: String::new(),
        }
    }

    fn add_test_process(app: &mut PolygramApp) {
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

    #[test]
    fn renders_live_tree_and_process_panel_without_panicking() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_render");
        add_test_process(&mut app);
        let published = app.published();
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        ));
        let mut output = context.run_ui(input, |ctx| {
            polygram_canvas::register_inter_fonts(ctx);
            egui_extras::loaders::install_image_loaders(ctx);
            egui::CentralPanel::default().show(ctx, |ui| render(&mut app, ui, &published));
        });
        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        for expected in [
            "Поли",
            "Рубка леса",
            "ОПИСАНИЕ",
            "Выполнение",
            "Доказательство выполнения",
            "ЧАТ С АГЕНТОМ",
            "Отправить",
            "Пауза",
        ] {
            assert!(
                rendered_text.contains(expected),
                "missing rendered text: {expected}"
            );
        }
        output.textures_delta.clear();
        assert_eq!(app.sidebar.selected_process.as_deref(), Some("205"));
        assert!(app.sidebar.expanded.contains("1"));
        assert!(app.sidebar.tree_visible);
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove sidebar render test directory");
    }

    #[test]
    fn live_selection_and_deletion_update_sidebar_state() {
        let (mut app, directory) = crate::app::test_support::test_app("sidebar_selection");
        add_test_process(&mut app);
        app.selected_objects = vec!["205".to_owned()];
        app.sidebar
            .descriptions
            .insert("205".to_owned(), "Заготовка древесины".to_owned());
        let published = app.published();
        sync_with_live_map(&mut app, &published);
        assert_eq!(app.sidebar.selected_process.as_deref(), Some("205"));

        app.apply_cmd(polygram_core::Command::RemoveObject {
            object: "205".to_owned(),
        });
        let published = app.published();
        sync_with_live_map(&mut app, &published);
        assert_eq!(app.sidebar.selected_process, None);
        assert!(!app.sidebar.descriptions.contains_key("205"));
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove sidebar selection test directory");
    }

    #[test]
    fn request_status_uses_entry_index_after_deletions() {
        let object = process("205", 7);
        let mut published = Published {
            rev: 1,
            dynamic: Default::default(),
            geometry: Default::default(),
            metric_defs: Vec::new(),
            camera_fit_requested: false,
            auto_screenshot: false,
        };
        published.dynamic.status = (0..8).map(|_| StatusCode::Expected).collect();
        assert!(!request_is_satisfied(&object, &published));
        published.dynamic.status[7] = StatusCode::Ok;
        assert!(request_is_satisfied(&object, &published));
        published.dynamic.status[7] = StatusCode::Surplus;
        assert!(request_is_satisfied(&object, &published));
    }
}

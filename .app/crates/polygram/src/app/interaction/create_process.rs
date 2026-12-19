//! Единый путь создания Процесса из корневого и объектного контекстных меню.

use polygram_core::{Command, NodeKind, Scope};
use polygram_core::runtime::Published;

use polygram_core::id_allocator::allocate_id;
use crate::app::log::LogCategory;
use crate::app::{persistence, PolygramApp};

use super::{cell_with_one_cell_gap, overlap_notification};

/// Создать, показать и сохранить Процесс в клетке экранной позиции.
///
/// Возвращает ID только после успешного добавления в движок. Ошибка не прерывает
/// приложение и не позволяет последующим этапам работать с несуществующим ID.
pub fn create_process_at(
    app: &mut PolygramApp,
    position: egui::Pos2,
    parent_id: Option<String>,
    published: &Published,
) -> Option<String> {
    let (cx, cy) = app.canvas.screen_to_cell(position);
    let existing_ids = app
        .canvas
        .objects
        .iter()
        .map(|object| object.id.clone())
        .collect::<Vec<_>>();
    let id = allocate_id(&existing_ids);
    let name = format!("Процесс {id}");
    let (width, height) = polygram_core::layout::footprint_for(NodeKind::Process, 0, 0);
    let (cx, cy) = cell_with_one_cell_gap(
        &app.canvas.objects,
        cx,
        cy,
        width as i32,
        height as i32,
    );
    let command = Command::AddObject {
        id: Some(id.clone()),
        name: name.clone(),
        kind: NodeKind::Process,
        at: Some([cx, cy]),
        parent: parent_id,
        direction: None,
        author: None,
        icon: None,
        description: None,
    };
    if let Err(error) = app.engine.apply(Scope::Root, command) {
        app.log_event(
            LogCategory::Error,
            "create_object_error",
            Some(&id),
            format!("Не удалось создать Процесс «{name}»: {error}"),
            None,
            None,
            true,
        );
        return None;
    }
    app.sync_canvas_from_engine();
    app.log_event(
        LogCategory::State,
        "create_object",
        Some(&id),
        format!("Создан Процесс «{name}» в клетке ({cx},{cy}), размер {width}×{height}"),
        None,
        None,
        true,
    );
    overlap_notification::compute_and_set_notifications(app, &[id.clone()], published);
    if let Err(error) = persistence::save_now_result(app) {
        app.log_event(
            LogCategory::Error,
            "create_object_save_error",
            Some(&id),
            format!("Процесс создан, но не сохранён: {error}"),
            None,
            None,
            true,
        );
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::id::unique_id;
    use crate::app::persistence::set_path_for_tests;

    #[test]
    fn creates_and_renders_process_after_deletions_at_minimum_zoom() {
        let directory = std::env::temp_dir().join(unique_id("polygram_create_process_test"));
        std::fs::create_dir_all(&directory).unwrap();
        let workspace = directory.join("polygram.workspace.json");
        let mut app = PolygramApp::new();
        set_path_for_tests(&mut app, workspace.clone());
        app.engine = polygram_core::Engine::new();
        app.sources = crate::app::sources::SourcesState::new();
        for (id, x) in [("001", 100), ("002", 140)] {
            app.engine
                .apply(
                    Scope::Root,
                    Command::AddObject {
                        id: Some(id.to_owned()),
                        name: format!("Process {id}"),
                        kind: NodeKind::Process,
                        author: None,
                        at: Some([x, 80]),
                        parent: None,
                        direction: None,
                        icon: None,
                        description: None,
                    },
                )
                .unwrap();
        }
        app.sync_canvas_from_engine();
        for id in ["001", "002"] {
            app.engine
                .apply(
                    Scope::Root,
                    Command::RemoveObject {
                        object: id.to_owned(),
                    },
                )
                .unwrap();
        }
        app.sync_canvas_from_engine();
        app.canvas.camera.zoom = 0.1;
        app.canvas.camera.offset = egui::vec2(2464.0, 4816.0);
        let published = app.published().clone();
        let created = create_process_at(&mut app, egui::pos2(640.0, 400.0), None, &published)
            .expect("shared Create > Process path must create an object");
        assert!(app.canvas.objects.iter().any(|object| object.id == created));
        let saved = std::fs::read_to_string(&workspace).unwrap();
        assert!(saved.contains(&created));

        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        ));
        let mut frame = eframe::Frame::_new_kittest();
        let mut output = context.run_ui(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                <PolygramApp as eframe::App>::ui(&mut app, ui, &mut frame);
            });
        });
        output.textures_delta.clear();
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

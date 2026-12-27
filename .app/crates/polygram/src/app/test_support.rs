use crate::app::{PolygramApp, persistence, sources};
use polygram_core::Engine;

pub(crate) fn test_app(name: &str) -> (PolygramApp, std::path::PathBuf) {
    let directory = std::env::temp_dir().join(format!(
        "polygram_native_window_{name}_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("create native window test directory");
    let mut app = PolygramApp::new();
    // Общий для всех тестов файл карты могла в этот миг переписывать соседняя проверка.
    app.lost_map = None;
    persistence::unfreeze(&mut app);
    persistence::set_path_for_tests(&mut app, directory.join("workspace.json"));
    app.engine = Engine::new();
    app.sources = sources::SourcesState::new();
    app.runs = Default::default();
    app.sync_canvas_from_engine();
    (app, directory)
}

pub(crate) fn viewport_input(
    fullscreen: bool,
    maximized: bool,
    position: [f32; 2],
    size: [f32; 2],
) -> egui::RawInput {
    let mut input = egui::RawInput::default();
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(1920.0, 1080.0),
    ));
    let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
    viewport.fullscreen = Some(fullscreen);
    viewport.maximized = Some(maximized);
    viewport.minimized = Some(false);
    viewport.outer_rect = Some(egui::Rect::from_min_size(
        egui::pos2(position[0], position[1]),
        egui::vec2(size[0], size[1]),
    ));
    viewport.inner_rect = Some(egui::Rect::from_min_size(
        egui::pos2(position[0], position[1]),
        egui::vec2(size[0], size[1]),
    ));
    input
}

pub(crate) fn run_ui(
    context: &egui::Context,
    input: egui::RawInput,
    contents: impl FnMut(&egui::Context),
) -> egui::FullOutput {
    let mut output = context.run_pass(input, contents);
    output.textures_delta.clear();
    output
}

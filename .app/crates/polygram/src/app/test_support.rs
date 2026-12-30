use crate::app::{persistence, sources, PolygramApp};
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

/// Рисует экран в окне заданной ширины и возвращает видимый текст. Текст за правым краем — ошибка.
pub fn drawn(
    app: &mut PolygramApp,
    width: f32,
    mut draw: impl FnMut(&mut PolygramApp, &mut egui::Ui),
) -> String {
    let context = egui::Context::default();
    polygram_canvas::register_inter_fonts(&context);
    let mut shown = String::new();
    for _ in 0..3 {
        let mut input = viewport_input(false, false, [0.0, 0.0], [width, 900.0]);
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::new(width, 900.0),
        ));
        let mut output = context.run_ui(input, |ui| draw(app, ui));
        output.textures_delta.clear();
        shown.clear();
        for clipped in &output.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                let right = text.pos.x + text.galley.rect.right();
                assert!(
                    right <= width + 1.0,
                    "{} вышел за край окна {width}",
                    text.galley.text()
                );
                shown += &format!("{}\n", text.galley.text());
            }
        }
    }
    shown
}

/// Где стоит элемент с такой подписью. У кнопки-иконки она видна только здесь и в подсказке.
pub(crate) fn labelled(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    let update = output
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("включите enable_accesskit до кадра");
    let node = update
        .nodes
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.label().is_some_and(|own| own.starts_with(label)))?;
    let area = node.bounds()?;
    let scale = output.pixels_per_point;
    Some(egui::pos2((area.x0 + area.x1) as f32, (area.y0 + area.y1) as f32) / (2.0 * scale))
}

//! Оболочка egui Polygram: главное окно и холст.
//! Точка входа приложения: отрисовывает фон и точечную сетку холста в CentralPanel.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
#[cfg(windows)]
mod fullscreen_cursor;
mod graphics;

use app::PolygramApp;

fn load_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/favicon.png"))
        .expect("Failed to load favicon.png");
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result {
    if let Err(error) = app::prepare_paths() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Polygram")
            .set_description(error)
            .show();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_title("Polygram")
            .with_fullscreen(true)
            .with_active(true)
            .with_icon(load_icon()),
        ..Default::default()
    };
    graphics::run(options, |cc| {
        #[cfg(windows)]
        fullscreen_cursor::install(cc);
        let mut app = PolygramApp::new();
        if let Err(error) = app.enable_mcp(&cc.egui_ctx) {
            eprintln!("Не удалось запустить локальный MCP-канал: {error}");
        }
        app.start_quick_call(&cc.egui_ctx);
        Box::new(app)
    })
}

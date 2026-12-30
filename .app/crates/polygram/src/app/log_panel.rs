use crate::app::log::LogCategory;
use crate::app::{controls, design, PolygramApp};

impl PolygramApp {
    pub(crate) fn open_log_panel(&mut self) {
        self.log_panel_open = true;
        self.log_event(
            LogCategory::Ui,
            "log_panel_open",
            None,
            "Журнал открыт".to_owned(),
            None,
            None,
            true,
        );
    }
}

pub(super) fn render_log_panel(app: &mut PolygramApp, ui: &mut egui::Ui) {
    if app.log_panel_open {
        let screen_rect = ui.ctx().viewport_rect();
        let log_window_id = egui::Id::new("log_window");
        egui::Window::new("")
            .id(log_window_id)
            .title_bar(false)
            .drag_area(egui::containers::WindowDrag::Off)
            .frame(design::window_frame(&app.canvas.theme))
            .default_pos(egui::pos2(screen_rect.right() - 380.0, 0.0))
            .default_size(egui::vec2(380.0, screen_rect.height()))
            .resizable(false)
            .collapsible(false)
            .show(ui.ctx(), |ui| {
                if controls::head(ui, "Журнал", "Что происходило в Polygram", None)
                {
                    app.log_panel_open = false;
                }
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 24,
                        top: 0,
                        right: 24,
                        bottom: 16,
                    })
                    .show(ui, |ui| app.log_state.render_sidebar(ui));
            });
    }
    if app.log_panel_was_open && !app.log_panel_open {
        app.log_event(
            LogCategory::Ui,
            "log_panel_close",
            None,
            "Боковая панель лога закрыта".to_owned(),
            None,
            None,
            true,
        );
    }
    app.log_panel_was_open = app.log_panel_open;
}

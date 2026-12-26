use crate::app::log::LogCategory;
use crate::app::{design, PolygramApp};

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
                let theme = &app.canvas.theme;
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 16,
                        top: 16,
                        right: 16,
                        bottom: 10,
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            design::window_title(ui, theme, "Журнал");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if design::icon_button(
                                        ui,
                                        theme,
                                        egui_lucide::Lucide::X,
                                        "Закрыть",
                                    )
                                    .clicked()
                                    {
                                        app.log_panel_open = false;
                                    }
                                },
                            );
                        });
                    });
                app.log_state.render_sidebar(ui);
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

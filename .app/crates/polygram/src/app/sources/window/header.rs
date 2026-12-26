use egui::Margin;

use super::Action;
use crate::app::{design, PolygramApp};

pub(super) fn render_header(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    actions: &mut Vec<Action>,
    window_id: egui::Id,
) -> bool {
    let theme = &app.canvas.theme;
    let mut dragged = false;
    egui::Frame::new()
        .fill(theme.window_bg)
        .inner_margin(Margin {
            left: 20,
            top: 18,
            right: 20,
            bottom: 14,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let title = design::window_title(ui, theme, "Источники данных");
                let mut drag_rect = title.rect;
                drag_rect.max.x = drag_rect.min.x + 240.0;
                dragged = design::drag_window(
                    ui,
                    window_id,
                    drag_rect,
                    &mut app.sources.ui.view.window_position,
                )
                .dragged();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if design::icon_button(ui, theme, egui_lucide::Lucide::X, "Закрыть").clicked()
                    {
                        app.sources.ui.view.open = false;
                    }
                    if design::secondary_button(ui, theme, "+ Добавить источник").clicked()
                    {
                        actions.push(Action::AddSource);
                    }
                });
            });
        });
    dragged
}

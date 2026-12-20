use egui::{Rect, Vec2};

use crate::app::{design, PolygramApp};

const SEARCH_INPUT_INSET: f32 = 92.0;

pub(super) fn render_search(ui: &mut egui::Ui, app: &mut PolygramApp, window_width: f32) {
    let theme = &app.canvas.theme;
    let input_width = (window_width - SEARCH_INPUT_INSET).max(1.0);
    design::input_frame(theme, false, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            design::paint_icon(
                ui,
                Rect::from_center_size(ui.cursor().min + Vec2::splat(7.0), Vec2::splat(14.0)),
                egui_lucide::Lucide::Search,
                theme.text_dim,
            );
            ui.add_space(18.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.sources.ui.view.search)
                    .frame(egui::Frame::NONE)
                    .hint_text("Поиск по источникам и показателям")
                    .desired_width(input_width),
            );
        });
    });
}

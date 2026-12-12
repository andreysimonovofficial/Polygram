use egui::{Rect, Vec2};

use crate::app::{design, PolygramApp};

pub(super) fn render_search(ui: &mut egui::Ui, app: &mut PolygramApp) {
    let theme = &app.canvas.theme;
    design::input_frame(theme, false, false).show(ui, |ui| {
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
                    .desired_width(f32::INFINITY),
            );
        });
    });
}

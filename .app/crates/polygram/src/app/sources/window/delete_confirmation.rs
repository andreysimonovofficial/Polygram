use egui::Margin;

use crate::app::{design, PolygramApp};

pub(super) fn render_delete_confirmation(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(source_id) = app.sources.ui.confirm_delete.clone() else {
        return;
    };
    egui::Modal::new(egui::Id::new("delete_source_confirmation"))
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .frame(design::window_frame(&app.canvas.theme))
        .show(ctx, |ui| {
            ui.set_width(400.0);
            let theme = &app.canvas.theme;
            egui::Frame::new()
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    design::window_title(ui, theme, "Удалить источник");
                    ui.add_space(12.0);
                    design::label(
                        ui,
                        theme,
                        "Связи будут отключены. Последние значения и история сохранятся.",
                    );
                    ui.add_space(18.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if design::primary_button(ui, theme, "Удалить").clicked() {
                            app.sources.registry_mut().set_deleted(&source_id, true);
                            app.sources.ui.confirm_delete = None;
                        }
                        if design::secondary_button(ui, theme, "Отмена").clicked() {
                            app.sources.ui.confirm_delete = None;
                        }
                    });
                });
        });
}

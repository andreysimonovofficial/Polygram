use egui::Margin;

use crate::app::{design, PolygramApp};

pub(super) fn render_delete_confirmation(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(confirmation) = app.sources.ui.confirm_delete.clone() else {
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
                    let is_group = confirmation.source_ids.len() > 1;
                    let title = if confirmation.permanent {
                        if is_group {
                            "Удалить подключения безвозвратно"
                        } else {
                            "Удалить подключение безвозвратно"
                        }
                    } else if is_group {
                        "Отключить подключения"
                    } else {
                        "Удалить подключение"
                    };
                    design::window_title(ui, theme, title);
                    ui.add_space(12.0);
                    design::label(
                        ui,
                        theme,
                        if confirmation.permanent {
                            "Подключения, их показатели, значения и история будут удалены без возможности восстановления."
                        } else {
                            "Связи будут отключены. Последние значения и история сохранятся."
                        },
                    );
                    ui.add_space(18.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = if confirmation.permanent {
                            "Удалить безвозвратно"
                        } else {
                            "Удалить"
                        };
                        if design::primary_button(ui, theme, button).clicked() {
                            for source_id in &confirmation.source_ids {
                                if confirmation.permanent {
                                    app.sources.registry_mut().remove_source(source_id);
                                } else {
                                    app.sources.registry_mut().set_deleted(source_id, true);
                                }
                            }
                            app.sources
                                .ui
                                .selected_sources
                                .retain(|id| !confirmation.source_ids.contains(id));
                            if app
                                .sources
                                .ui
                                .view
                                .selected_source
                                .as_ref()
                                .is_some_and(|id| confirmation.permanent && confirmation.source_ids.contains(id))
                            {
                                app.sources.ui.view.selected_source = None;
                                app.sources.ui.view.selected_metric = None;
                            }
                            app.sources.ui.confirm_delete = None;
                        }
                        if design::secondary_button(ui, theme, "Отмена").clicked() {
                            app.sources.ui.confirm_delete = None;
                        }
                    });
                });
        });
}

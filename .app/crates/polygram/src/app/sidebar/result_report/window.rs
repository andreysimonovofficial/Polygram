//! Окно «Отметить результат».

use super::*;

pub(in super::super) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(mut report) = app.sidebar.result_report.clone() else {
        return;
    };
    let metrics = app.result_metrics(&report.process_id);
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut confirm = false;
    egui::Modal::new(egui::Id::new("result_report_window"))
        .backdrop_color(egui::Color32::from_black_alpha(modal::MODAL_OVERLAY_ALPHA))
        .frame(modal::modal_frame())
        .show(ctx, |ui| {
            ui.set_width(540.0);
            close |= crate::app::controls::head(
                ui,
                "Отметить как результат",
                "Число прибавится к факту, =5 заменит его. Пустая строка не изменится",
                None,
            );
            egui::Frame::new()
                .inner_margin(Margin {
                    left: 20,
                    top: 4,
                    right: 20,
                    bottom: 16,
                })
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(352.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            for metric in &metrics {
                                let value = report.values.entry(metric.id.clone()).or_default();
                                // Имя и единица видны рядом, поэтому в подсказке только сам факт.
                                let hint = if metric.fact.is_null() {
                                    "Значение".to_owned()
                                } else {
                                    metric.fact.to_string()
                                };
                                let field = ui
                                    .push_id(&metric.id, |ui| {
                                        render_value_row(
                                            ui,
                                            metric.kind,
                                            &metric.title,
                                            value,
                                            &hint,
                                            &metric.unit,
                                        )
                                    })
                                    .inner;
                                if field.changed() {
                                    report.error = None;
                                }
                                confirm |= field.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                                field.on_hover_text(format!(
                                    "Сейчас: {}",
                                    metric.shown(&metric.fact)
                                ));
                            }
                        });
                    if let Some(error) = &report.error {
                        ui.add_space(8.0);
                        ui.label(RichText::new(error).color(style::LIVE_RED));
                    }
                });
            confirm |= crate::app::controls::foot(ui, "Сохранить");
        });
    if confirm {
        match app.apply_result_report(&report, None, Marker::Person) {
            Ok(_) => close = true,
            Err(error) => report.error = Some(error),
        }
    }
    app.sidebar.result_report = (!close).then_some(report);
}

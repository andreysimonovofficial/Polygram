//! Кому переслать сообщение.

use super::*;

pub(super) fn render_forward_picker(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some((source_id, message_index)) = app.sidebar.forward_message.clone() else {
        return;
    };
    let targets = app.allowed_message_targets(&source_id);
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut selected = None;
    egui::Modal::new(egui::Id::unique("forward_message_window"))
        .backdrop_color(egui::Color32::from_black_alpha(
            polygram_canvas::modal::MODAL_OVERLAY_ALPHA,
        ))
        .frame(polygram_canvas::modal::modal_frame())
        .show(ctx, |ui| {
            ui.set_min_size(egui::vec2(440.0, 220.0));
            ui.set_max_size(egui::vec2(520.0, 440.0));
            if crate::app::controls::head(
                ui,
                "Передать сообщение",
                "Только разрешённые иерархией и связями получатели",
                None,
            ) {
                close = true;
            }
            if targets.is_empty() {
                ui.label("Нет разрешённых получателей для этого узла.");
            } else {
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for target in &targets {
                            if crate::app::controls::list_item(
                                ui,
                                None,
                                &format!("{}  #{}", target.name, target.id),
                                false,
                            )
                            .clicked()
                            {
                                selected = Some(target.id.clone());
                            }
                        }
                    });
            }
            if crate::app::controls::foot(ui, "Готово") {
                close = true;
            }
        });
    if let Some(target_id) = selected {
        if let Err(error) = app.forward_message_to(&source_id, message_index, &target_id) {
            app.append_agent_chat(
                &source_id,
                format!("Не удалось передать сообщение: {error}"),
                "forward-error",
                Vec::new(),
            );
            persistence::save_now(app);
        }
    }
    if close {
        app.sidebar.forward_message = None;
    }
}

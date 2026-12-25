//! Окно «Эксперименты»: функции, которые можно включить и оценить до решения об их судьбе.

use egui::Margin;

use super::{design, persistence, PolygramApp};

pub(super) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    if !app.experiments_open {
        return;
    }
    let theme = app.canvas.theme;
    let mut spread_lines = app.canvas.spread_lines();
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    egui::Modal::new(egui::Id::new("experiments_window"))
        .backdrop_color(egui::Color32::from_black_alpha(
            polygram_canvas::modal::MODAL_OVERLAY_ALPHA,
        ))
        .frame(design::window_frame(&theme))
        .show(ctx, |ui| {
            egui::Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.set_width(348.0);
                ui.horizontal(|ui| {
                    design::window_title(ui, &theme, "Экспериментальные функции");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close |= design::icon_button(ui, &theme, egui_lucide::Lucide::X, "Закрыть")
                            .clicked();
                    });
                });
                ui.add_space(10.0);
                ui.checkbox(&mut spread_lines, "Новое построение путей линий связи");
                design::muted(
                    ui,
                    &theme,
                    "Линии обходят друг друга. Если обход вдвое длиннее, линии пересекаются.",
                );
            });
        });
    if spread_lines != app.canvas.spread_lines() {
        app.canvas.set_spread_lines(spread_lines);
        persistence::save_now(app);
    }
    if close {
        app.experiments_open = false;
    }
}

#[cfg(test)]
mod tests {
    use crate::app::persistence;
    use crate::app::test_support::{run_ui, test_app, viewport_input};

    #[test]
    fn checkbox_switches_line_routing_and_survives_restart() {
        let (mut app, directory) = test_app("experiments_window");
        app.experiments_open = true;
        let context = egui::Context::default();
        let mut label = None;
        for _ in 0..3 {
            let output = run_ui(&context, viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]), |ctx| {
                super::render(&mut app, ctx)
            });
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape {
                    if text.galley.text() == "Новое построение путей линий связи" {
                        label = Some(text.pos + text.galley.size() * 0.5);
                    }
                }
            }
        }
        let position = label.expect("experiment is listed");
        assert!(!app.canvas.spread_lines());
        for pressed in [true, false] {
            let mut input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            input.events = vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            run_ui(&context, input, |ctx| super::render(&mut app, ctx));
        }
        assert!(app.canvas.spread_lines());

        let file = std::fs::read(directory.join("workspace.json")).expect("saved workspace");
        let saved: persistence::WorkspaceSnapshot =
            serde_json::from_slice(&file).expect("read workspace");
        app.canvas.set_spread_lines(false);
        persistence::restore(&mut app, saved).expect("restore workspace");
        assert!(app.canvas.spread_lines());
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove experiments directory");
    }
}

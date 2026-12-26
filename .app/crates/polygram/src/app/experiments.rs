//! Окно «Эксперименты»: функции, которые можно включить и оценить до решения об их судьбе.

use egui::Margin;

use super::{design, persistence, PolygramApp};

pub(super) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    if !app.experiments_open {
        return;
    }
    let theme = app.canvas.theme;
    let mut old_lines = app.canvas.old_lines();
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    egui::Modal::new(egui::Id::new("experiments_window"))
        // Карта не затемняется: иначе выбранный цвет фона не увидеть.
        .backdrop_color(egui::Color32::TRANSPARENT)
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
                ui.checkbox(&mut old_lines, "Старое построение путей линий связи");
                design::muted(
                    ui,
                    &theme,
                    "Линии не обходят друг друга и могут накладываться.",
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let bg = app.canvas.theme.bg;
                    let mut color = [bg.r(), bg.g(), bg.b()];
                    if ui.color_edit_button_srgb(&mut color).changed() {
                        app.canvas.set_background(Some(color));
                    }
                    design::label(ui, &theme, "Цвет фона карты");
                });
                if app.canvas.background().is_some() {
                    ui.add_space(6.0);
                    if design::secondary_button(ui, &theme, "Вернуть прежний цвет").clicked() {
                        app.canvas.set_background(None);
                    }
                }
            });
        });
    if old_lines != app.canvas.old_lines() {
        app.canvas.set_old_lines(old_lines);
        persistence::save_now(app);
    }
    // Пока цвет подбирают, карта сохраняется обычным автосохранением.
    if close {
        app.experiments_open = false;
    }
}

#[cfg(test)]
mod tests {
    use crate::app::persistence;
    use crate::app::test_support::{run_ui, test_app, viewport_input};

    #[test]
    fn map_background_is_unchanged_by_default_and_the_choice_survives_restart() {
        let (mut app, directory) = test_app("map_background");
        let theme = polygram_canvas::Theme::dark().bg;
        assert_eq!((app.canvas.theme.bg, app.canvas.background()), (theme, None));
        app.canvas.set_background(Some([10, 12, 14]));
        persistence::save_now(&mut app);
        let file = std::fs::read(directory.join("workspace.json")).expect("saved workspace");
        let mut json: serde_json::Value = serde_json::from_slice(&file).expect("read json");
        let saved = serde_json::from_value(json.clone()).expect("read workspace");
        app.canvas.set_background(None);
        assert_eq!(app.canvas.theme.bg, theme);
        persistence::restore(&mut app, saved).expect("restore workspace");
        assert_eq!(app.canvas.background(), Some([10, 12, 14]));
        // Карта прежней версии открывается с прежним фоном.
        json["view"].as_object_mut().expect("view").remove("map_background");
        let before = serde_json::from_value(json).expect("previous workspace");
        persistence::restore(&mut app, before).expect("restore previous workspace");
        assert_eq!(app.canvas.theme.bg, theme);
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove background directory");
    }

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
                    if text.galley.text() == "Старое построение путей линий связи" {
                        label = Some(text.pos + text.galley.size() * 0.5);
                    }
                }
            }
        }
        let position = label.expect("experiment is listed");
        assert!(!app.canvas.old_lines());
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
        assert!(app.canvas.old_lines());

        let file = std::fs::read(directory.join("workspace.json")).expect("saved workspace");
        let saved: persistence::WorkspaceSnapshot =
            serde_json::from_slice(&file).expect("read workspace");
        // Карта прежней версии открывается с новым построением.
        let mut before: serde_json::Value = serde_json::from_slice(&file).expect("read json");
        let view = before["view"].as_object_mut().expect("view");
        view.remove("old_lines");
        view.insert("spread_lines".to_owned(), false.into());
        let before = serde_json::from_value(before).expect("previous workspace");
        persistence::restore(&mut app, before).expect("restore previous workspace");
        assert!(!app.canvas.old_lines());
        persistence::restore(&mut app, saved).expect("restore workspace");
        assert!(app.canvas.old_lines());
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove experiments directory");
    }
}

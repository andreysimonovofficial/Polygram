//! Раздел настроек «Карта»: цвет фона и построение линий.

use super::{design, persistence, PolygramApp};
use crate::app::guide;

pub(super) fn render(app: &mut PolygramApp, ui: &mut egui::Ui) {
    let theme = app.canvas.theme;
    let color_row = ui.horizontal(|ui| {
        let bg = app.canvas.theme.bg;
        let mut color = [bg.r(), bg.g(), bg.b()];
        // Пока цвет подбирают, карта сохраняется обычным автосохранением.
        if ui.color_edit_button_srgb(&mut color).changed() {
            app.canvas.set_background(Some(color));
        }
        design::label(ui, &theme, "Цвет фона");
        if app.canvas.background().is_some()
            && crate::app::controls::plain(ui, "Вернуть обычный").clicked()
        {
            app.canvas.set_background(None);
        }
    });
    guide::mark_response(ui, "setting:background", &color_row.response);
    ui.add_space(16.0);
    let mut old_lines = app.canvas.old_lines();
    let choice =
        crate::app::controls::checkbox(ui, &mut old_lines, "Старое построение линий связи");
    guide::mark_response(ui, "setting:lines", &choice);
    if choice.changed() {
        app.canvas.set_old_lines(old_lines);
        persistence::save_now(app);
    }
    design::muted(
        ui,
        &theme,
        "Линии не обходят друг друга и могут накладываться.",
    );
}

#[cfg(test)]
mod tests {
    use crate::app::persistence;
    use crate::app::test_support::{run_ui, test_app, viewport_input};

    #[test]
    fn map_background_is_almost_black_by_default_and_the_choice_survives_restart() {
        let (mut app, directory) = test_app("map_background");
        let theme = egui::Color32::from_rgb(6, 6, 6);
        assert_eq!(
            (app.canvas.theme.bg, app.canvas.background()),
            (theme, None)
        );
        app.canvas.set_background(Some([10, 12, 14]));
        persistence::save_now(&mut app);
        let file = std::fs::read(directory.join("workspace.json")).expect("saved workspace");
        let mut json: serde_json::Value = serde_json::from_slice(&file).expect("read json");
        let saved = serde_json::from_value(json.clone()).expect("read workspace");
        app.canvas.set_background(None);
        assert_eq!(app.canvas.theme.bg, theme);
        persistence::restore(&mut app, saved).expect("restore workspace");
        assert_eq!(app.canvas.background(), Some([10, 12, 14]));
        // Карта прежней версии открывается с обычным фоном.
        json["view"]
            .as_object_mut()
            .expect("view")
            .remove("map_background");
        let before = serde_json::from_value(json).expect("previous workspace");
        persistence::restore(&mut app, before).expect("restore previous workspace");
        assert_eq!(app.canvas.theme.bg, theme);
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove background directory");
    }

    #[test]
    fn checkbox_switches_line_routing_and_survives_restart() {
        let (mut app, directory) = test_app("experiments_window");
        app.open_settings(crate::app::settings_window::Section::Map);
        let context = egui::Context::default();
        let mut label = None;
        for _ in 0..3 {
            let output = run_ui(
                &context,
                viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]),
                |ctx| crate::app::settings_window::render(&mut app, ctx),
            );
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape {
                    if text.galley.text() == "Старое построение линий связи"
                    {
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
            run_ui(&context, input, |ctx| {
                crate::app::settings_window::render(&mut app, ctx)
            });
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

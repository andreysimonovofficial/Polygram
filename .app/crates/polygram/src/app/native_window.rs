use crate::app::PolygramApp;

/// Что ещё надо сделать при первом показе окна.
#[derive(Default)]
pub struct Startup {
    pub(crate) fullscreen: bool,
    /// Polygram открыли свёрнутым: вместе с Windows или после обновления.
    pub(crate) minimize: bool,
    pub(crate) image_loaders: bool,
    pub(crate) fonts: bool,
}

impl PolygramApp {
    /// Сбрасывает рассинхронизированный нативный флаг и заново применяет размер монитора.
    fn force_fullscreen(ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
    }

    /// Принудительно применяет Full Screen после создания нативного окна.
    pub(super) fn update_native_window(&mut self, ctx: &egui::Context) {
        // Размер маленького окна сервера не запоминается как размер карты.
        if self.update_background(ctx, crate::graphics::window_works()) {
            return;
        }
        if self.handle_fullscreen_shortcut(ctx) {
            return;
        }
        if self.startup.fullscreen {
            Self::force_fullscreen(ctx);
            if ctx.input(|input| input.viewport().fullscreen) == Some(true) {
                self.startup.fullscreen = false;
            }
            return;
        }
        self.minimize_after_start(ctx, crate::graphics::window_works());
        self.track_native_window(ctx);
    }

    /// Сворачивает окно, только когда графика проверена: без первых кадров
    /// Polygram решил бы, что окно не открылось, и перезапустился.
    fn minimize_after_start(&mut self, ctx: &egui::Context, drawn: bool) {
        if self.startup.minimize && drawn {
            self.startup.minimize = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    fn handle_fullscreen_shortcut(&mut self, ctx: &egui::Context) -> bool {
        let pressed =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F11));
        if !pressed {
            return false;
        }

        let fullscreen =
            self.startup.fullscreen || ctx.input(|input| input.viewport().fullscreen == Some(true));
        self.set_fullscreen(ctx, !fullscreen);
        true
    }

    /// Запоминает геометрию только оконного представления.
    fn track_native_window(&mut self, ctx: &egui::Context) {
        let (fullscreen, maximized, minimized, outer_rect, inner_rect) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.fullscreen,
                viewport.maximized,
                viewport.minimized,
                viewport.outer_rect,
                viewport.inner_rect,
            )
        });
        if fullscreen != Some(false) || minimized == Some(true) {
            return;
        }

        self.window.maximized = maximized.unwrap_or(false);
        if self.window.maximized {
            return;
        }
        let (Some(outer_rect), Some(inner_rect)) = (outer_rect, inner_rect) else {
            return;
        };
        let position = [outer_rect.left(), outer_rect.top()];
        let size = [inner_rect.width(), inner_rect.height()];
        if position.iter().all(|value| value.is_finite())
            && size.iter().all(|value| value.is_finite() && *value > 0.0)
        {
            self.window.position = Some(position);
            self.window.size = size;
        }
    }

    /// Переключает borderless Full Screen и восстанавливает сохранённую оконную геометрию.
    pub fn set_fullscreen(&mut self, ctx: &egui::Context, fullscreen: bool) {
        let startup_was_pending = self.startup.fullscreen;
        self.startup.fullscreen = false;
        let current = ctx.input(|input| input.viewport().fullscreen);
        if fullscreen {
            self.track_native_window(ctx);
            Self::force_fullscreen(ctx);
            return;
        }
        if current == Some(false) && !startup_was_pending {
            return;
        }

        self.window = self.window.sanitized();
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        if let Some([x, y]) = self.window.position {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(x, y)));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
            self.window.size[0],
            self.window.size[1],
        )));
        if self.window.maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::persistence;
    use crate::app::test_support::{run_ui, test_app, viewport_input};

    fn f11_input(fullscreen: bool, position: [f32; 2], size: [f32; 2]) -> egui::RawInput {
        let mut input = viewport_input(fullscreen, false, position, size);
        input.events.push(egui::Event::Key {
            key: egui::Key::F11,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        input
    }

    #[test]
    fn f11_toggles_fullscreen_and_restores_window_geometry() {
        let (mut app, directory) = test_app("f11_fullscreen");
        app.startup.fullscreen = false;
        let expected = persistence::NativeWindowSnapshot {
            position: Some([130.0, 90.0]),
            size: [1440.0, 900.0],
            maximized: false,
        };
        app.window = expected;
        let context = egui::Context::default();

        let output = run_ui(
            &context,
            f11_input(false, [130.0, 90.0], [1440.0, 900.0]),
            |ctx| app.update_native_window(ctx),
        );
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .starts_with(&[
                egui::ViewportCommand::Fullscreen(false),
                egui::ViewportCommand::Fullscreen(true),
            ]));

        let output = run_ui(
            &context,
            f11_input(true, [0.0, 0.0], [1920.0, 1080.0]),
            |ctx| app.update_native_window(ctx),
        );
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .starts_with(&[
                egui::ViewportCommand::Fullscreen(false),
                egui::ViewportCommand::Maximized(false),
                egui::ViewportCommand::OuterPosition(egui::pos2(130.0, 90.0)),
                egui::ViewportCommand::InnerSize(egui::vec2(1440.0, 900.0)),
            ]));
        assert_eq!(app.window, expected);

        drop(app);
        std::fs::remove_dir_all(directory).expect("remove F11 test directory");
    }

    #[test]
    fn f11_can_cancel_startup_fullscreen_before_native_state_is_reported() {
        let (mut app, directory) = test_app("f11_startup_fullscreen");
        let expected = persistence::NativeWindowSnapshot {
            position: Some([130.0, 90.0]),
            size: [1440.0, 900.0],
            maximized: false,
        };
        app.window = expected;
        let context = egui::Context::default();

        let output = run_ui(
            &context,
            f11_input(false, [0.0, 0.0], [1200.0, 800.0]),
            |ctx| app.update_native_window(ctx),
        );
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .starts_with(&[
                egui::ViewportCommand::Fullscreen(false),
                egui::ViewportCommand::Maximized(false),
                egui::ViewportCommand::OuterPosition(egui::pos2(130.0, 90.0)),
                egui::ViewportCommand::InnerSize(egui::vec2(1440.0, 900.0)),
            ]));
        assert!(!app.startup.fullscreen);

        drop(app);
        std::fs::remove_dir_all(directory).expect("remove startup F11 test directory");
    }

    #[test]
    fn fullscreen_restores_normal_window_size_and_position() {
        let (mut app, directory) = test_app("normal_geometry");
        let context = egui::Context::default();
        let expected = persistence::NativeWindowSnapshot {
            position: Some([130.0, 90.0]),
            size: [1440.0, 900.0],
            maximized: false,
        };
        let normal = viewport_input(false, false, [130.0, 90.0], [1440.0, 900.0]);
        let _ = run_ui(&context, normal.clone(), |ctx| app.track_native_window(ctx));
        assert_eq!(app.window, expected);

        let output = run_ui(&context, normal, |ctx| app.set_fullscreen(ctx, true));
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .starts_with(&[
                egui::ViewportCommand::Fullscreen(false),
                egui::ViewportCommand::Fullscreen(true),
            ]));

        let fullscreen = viewport_input(true, false, [0.0, 0.0], [1920.0, 1080.0]);
        let _ = run_ui(&context, fullscreen.clone(), |ctx| {
            app.track_native_window(ctx)
        });
        assert_eq!(app.window, expected);

        let output = run_ui(&context, fullscreen, |ctx| app.set_fullscreen(ctx, false));
        assert_eq!(
            output.viewport_output[&egui::ViewportId::ROOT].commands,
            vec![
                egui::ViewportCommand::Fullscreen(false),
                egui::ViewportCommand::Maximized(false),
                egui::ViewportCommand::OuterPosition(egui::pos2(130.0, 90.0)),
                egui::ViewportCommand::InnerSize(egui::vec2(1440.0, 900.0)),
            ]
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove native window test directory");
    }

    #[test]
    fn startup_forces_fullscreen_without_overwriting_saved_window_geometry() {
        let (mut app, directory) = test_app("startup_fullscreen");
        let context = egui::Context::default();
        let expected = persistence::NativeWindowSnapshot {
            position: Some([170.0, 110.0]),
            size: [1360.0, 820.0],
            maximized: false,
        };
        app.window = expected;

        let transient = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        let output = run_ui(&context, transient, |ctx| app.update_native_window(ctx));
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .starts_with(&[
                egui::ViewportCommand::Fullscreen(false),
                egui::ViewportCommand::Fullscreen(true),
            ]));
        assert!(app.startup.fullscreen);
        assert_eq!(app.window, expected);

        let fullscreen = viewport_input(true, false, [0.0, 0.0], [2048.0, 864.0]);
        let output = run_ui(&context, fullscreen.clone(), |ctx| {
            app.update_native_window(ctx)
        });
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .starts_with(&[
                egui::ViewportCommand::Fullscreen(false),
                egui::ViewportCommand::Fullscreen(true),
            ]));
        assert!(!app.startup.fullscreen);
        assert_eq!(app.window, expected);

        let output = run_ui(&context, fullscreen.clone(), |ctx| {
            app.set_fullscreen(ctx, true)
        });
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .starts_with(&[
                egui::ViewportCommand::Fullscreen(false),
                egui::ViewportCommand::Fullscreen(true),
            ]));

        let output = run_ui(&context, fullscreen, |ctx| app.set_fullscreen(ctx, false));
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::OuterPosition(egui::pos2(
                170.0, 110.0
            ))));
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::InnerSize(egui::vec2(1360.0, 820.0))));
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove native window test directory");
    }

    #[test]
    fn quiet_start_minimizes_once_and_only_after_the_window_is_drawn() {
        let (mut app, directory) = test_app("quiet_start");
        let context = egui::Context::default();
        let mut minimized = |app: &mut crate::app::PolygramApp, drawn| {
            let input = viewport_input(true, false, [0.0, 0.0], [1920.0, 1080.0]);
            run_ui(&context, input, |ctx| app.minimize_after_start(ctx, drawn)).viewport_output
                [&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::Minimized(true))
        };
        assert!(
            !minimized(&mut app, true),
            "обычный запуск не сворачивается"
        );
        app.startup.minimize = true;
        assert!(!minimized(&mut app, false));
        assert!(minimized(&mut app, true));
        assert!(
            !minimized(&mut app, true),
            "развёрнутое окно больше не сворачивается"
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove quiet start test directory");
    }

    #[test]
    fn maximized_window_restores_flag_without_losing_normal_geometry() {
        let (mut app, directory) = test_app("maximized_geometry");
        let context = egui::Context::default();
        let normal = viewport_input(false, false, [-240.0, 70.0], [1280.0, 760.0]);
        let _ = run_ui(&context, normal, |ctx| app.track_native_window(ctx));

        let maximized = viewport_input(false, true, [0.0, 0.0], [1920.0, 1040.0]);
        let _ = run_ui(&context, maximized, |ctx| app.track_native_window(ctx));
        assert_eq!(
            app.window,
            persistence::NativeWindowSnapshot {
                position: Some([-240.0, 70.0]),
                size: [1280.0, 760.0],
                maximized: true,
            }
        );

        let fullscreen = viewport_input(true, true, [0.0, 0.0], [1920.0, 1080.0]);
        let output = run_ui(&context, fullscreen, |ctx| app.set_fullscreen(ctx, false));
        assert_eq!(
            output.viewport_output[&egui::ViewportId::ROOT].commands,
            vec![
                egui::ViewportCommand::Fullscreen(false),
                egui::ViewportCommand::Maximized(false),
                egui::ViewportCommand::OuterPosition(egui::pos2(-240.0, 70.0)),
                egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 760.0)),
                egui::ViewportCommand::Maximized(true),
            ]
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove native window test directory");
    }
}

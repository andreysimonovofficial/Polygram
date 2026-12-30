//! Сервер без открытой карты: маленькое окно вместо обычного интерфейса.
//!
//! На сервер заходят редко, а карта зря его нагружает. Агенты, связь с ноутбуком
//! и обновления работают и так. Решение: `docs/DECISIONS/ADR-015-account-and-devices.md`.

use egui::ViewportCommand;

use crate::app::{design, PolygramApp};

const SIZE: egui::Vec2 = egui::vec2(380.0, 150.0);

/// Что сейчас показывает главное окно.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Background {
    #[default]
    Off,
    /// Окно ещё нужно уменьшить: сначала графика должна показать первые кадры.
    Entering,
    On,
}

fn closing_id() -> egui::Id {
    egui::Id::new("polygram_really_closing")
}

/// Polygram закрывается сам: перезапуск, обновление или пункт меню. Фон этому не мешает.
pub(super) fn mark_closing(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(closing_id(), true));
}

impl PolygramApp {
    pub(crate) fn in_background(&self) -> bool {
        self.background != Background::Off
    }

    /// Сервер аккаунта открывается сразу в фоне.
    pub(crate) fn start_in_background(&mut self) {
        if self.claude.is_server() && self.lost_map.is_none() {
            self.background = Background::Entering;
            self.startup.fullscreen = false;
            self.startup.minimize = false;
        }
    }

    /// Пункт меню «Фоновый режим».
    pub(crate) fn enter_background(&mut self) {
        if self.claude.is_server() && !self.in_background() {
            self.background = Background::Entering;
        }
    }

    /// Уменьшает окно и решает, что значит крестик. Возвращает `true`, пока карта скрыта.
    pub(super) fn update_background(&mut self, ctx: &egui::Context, drawn: bool) -> bool {
        let closing = ctx.input(|input| input.viewport().close_requested())
            && !ctx.data(|data| data.get_temp::<bool>(closing_id()).unwrap_or_default());
        if closing && !self.in_background() && self.claude.is_server() && self.lost_map.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.background = Background::Entering;
        }
        if self.background == Background::Entering && drawn {
            self.background = Background::On;
            // Открытые настройки в фоне не видны, но задерживали бы обновление.
            self.close_settings();
            for command in [
                ViewportCommand::Fullscreen(false),
                ViewportCommand::Maximized(false),
                ViewportCommand::InnerSize(SIZE),
                ViewportCommand::Resizable(false),
            ] {
                ctx.send_viewport_cmd(command);
            }
        }
        self.in_background()
    }

    pub(super) fn leave_background(&mut self, ctx: &egui::Context) {
        self.background = Background::Off;
        ctx.send_viewport_cmd(ViewportCommand::Resizable(true));
        self.startup.fullscreen = true;
        ctx.request_repaint();
    }

    pub(super) fn render_background(&mut self, ui: &mut egui::Ui) {
        let theme = self.canvas.theme;
        let waiting = self.actions.waiting();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                design::window_title(ui, &theme, "Polygram работает в фоне");
                if waiting {
                    design::muted(ui, &theme, "Агент ждёт Вашего решения.");
                }
                ui.add_space(12.0);
                if crate::app::controls::main(ui, "Войти").clicked() {
                    self.leave_background(ui.ctx());
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{run_ui, test_app, viewport_input};

    fn frame(
        app: &mut PolygramApp,
        ctx: &egui::Context,
        close: bool,
    ) -> (Vec<ViewportCommand>, String) {
        let mut input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        if close {
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .events
                .push(egui::ViewportEvent::Close);
        }
        let output = run_ui(ctx, input, |ctx| {
            app.update_background(ctx, true);
        });
        let commands = output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .clone();
        (commands, format!("{:?}", app.background))
    }

    #[test]
    fn server_opens_in_background_and_the_cross_returns_it_there() {
        let (mut app, directory) = test_app("background_server");
        let ctx = egui::Context::default();
        // Личное устройство: крестик закрывает Polygram, фона нет.
        app.start_in_background();
        assert!(!app.in_background());
        let (commands, _) = frame(&mut app, &ctx, true);
        assert!(!commands.contains(&ViewportCommand::CancelClose));

        app.claude.become_server_for_tests();
        app.start_in_background();
        let (commands, state) = frame(&mut app, &ctx, false);
        assert_eq!(state, "On");
        assert!(commands.contains(&ViewportCommand::InnerSize(SIZE)));
        // Крестик маленького окна закрывает Polygram.
        let (commands, _) = frame(&mut app, &ctx, true);
        assert!(!commands.contains(&ViewportCommand::CancelClose));

        app.leave_background(&ctx);
        assert!(!app.in_background() && app.startup.fullscreen);
        // Крестик карты возвращает маленькое окно и закрывает настройки: иначе обновление ждало бы их.
        app.open_settings(crate::app::settings_window::Section::Map);
        let (commands, state) = frame(&mut app, &ctx, true);
        assert!(commands.contains(&ViewportCommand::CancelClose));
        assert_eq!(state, "On");
        assert!(!app.settings_window.is_open());

        // Обновление и перезапуск закрывают Polygram и с открытой картой.
        app.leave_background(&ctx);
        mark_closing(&ctx);
        let (commands, state) = frame(&mut app, &ctx, true);
        assert!(!commands.contains(&ViewportCommand::CancelClose));
        assert_eq!(state, "Off");
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove background server directory");
    }
}

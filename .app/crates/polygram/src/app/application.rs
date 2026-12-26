use crate::app::log::LogCategory;
use crate::app::{persistence, PolygramApp};

impl PolygramApp {
    /// Закрывает приложение; состояние сохраняется при освобождении `PolygramApp`.
    pub fn close_application(ctx: &egui::Context) {
        super::background::mark_closing(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Сохраняет рабочее пространство и запускает новый экземпляр перед закрытием текущего.
    pub fn restart_application(&mut self, ctx: &egui::Context) {
        self.restart_application_with(ctx, spawn_new_instance);
    }

    fn restart_application_with(
        &mut self,
        ctx: &egui::Context,
        spawn: impl FnOnce() -> std::io::Result<()>,
    ) {
        if let Err(error) = persistence::save_now_result(self) {
            self.log_event(
                LogCategory::Error,
                "application_restart_save_error",
                None,
                format!("Перезапуск отменён: не удалось сохранить рабочее пространство: {error}"),
                None,
                None,
                true,
            );
            return;
        }
        match spawn() {
            Ok(()) => Self::close_application(ctx),
            Err(error) => self.log_event(
                LogCategory::Error,
                "application_restart_error",
                None,
                format!("Не удалось перезапустить приложение: {error}"),
                None,
                None,
                true,
            ),
        }
    }
}

/// Запускает новый экземпляр Polygram с теми же аргументами и средой.
pub(crate) fn spawn_new_instance() -> std::io::Result<()> {
    std::env::current_exe().and_then(|executable| {
        std::process::Command::new(executable)
            .args(std::env::args_os().skip(1))
            .spawn()
            .map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use crate::app::test_support::{run_ui, test_app, viewport_input};
    use crate::app::PolygramApp;

    #[test]
    fn close_application_sends_viewport_close() {
        let context = egui::Context::default();
        let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        let output = run_ui(&context, input, PolygramApp::close_application);
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Close));
    }

    #[test]
    fn restart_saves_workspace_and_closes_after_successful_spawn() {
        let (mut app, directory) = test_app("restart_success");
        let context = egui::Context::default();
        let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        let output = run_ui(&context, input, |ctx| {
            app.restart_application_with(ctx, || Ok(()))
        });
        assert!(directory.join("workspace.json").exists());
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Close));
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove restart test directory");
    }

    #[test]
    fn failed_restart_keeps_application_open() {
        let (mut app, directory) = test_app("restart_failure");
        let context = egui::Context::default();
        let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        let output = run_ui(&context, input, |ctx| {
            app.restart_application_with(ctx, || {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "test restart failure",
                ))
            })
        });
        assert!(!output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Close));
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove restart test directory");
    }
}

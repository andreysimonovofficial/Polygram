//! Окно «Резервные копии»: список версионных копий, ручная копия и восстановление.

use egui::Margin;

use crate::app::backups::{BackupEntry, BackupKind};
use crate::app::log::LogCategory;
use crate::app::{design, persistence, PolygramApp};

/// Состояние окна резервных копий.
#[derive(Default)]
pub struct BackupsUi {
    /// Окно открыто.
    pub open: bool,
    entries: Vec<BackupEntry>,
    confirm_restore: Option<BackupEntry>,
    message: Option<String>,
}

impl BackupsUi {
    fn refresh(&mut self, entries: Vec<BackupEntry>) {
        self.entries = entries;
    }
}

impl PolygramApp {
    /// Открывает окно резервных копий со свежим списком.
    pub(crate) fn open_backups_window(&mut self) {
        let entries = self.persistence.backups.list();
        self.backups_ui.refresh(entries);
        self.backups_ui.open = true;
        self.backups_ui.message = None;
    }

    /// Делает ручную копию и обновляет список.
    pub(crate) fn make_manual_backup(&mut self) -> Result<Option<std::path::PathBuf>, String> {
        let result = persistence::backup_now(self, BackupKind::Manual);
        let entries = self.persistence.backups.list();
        self.backups_ui.refresh(entries);
        result
    }

    /// Восстанавливает карту из копии и перезапускает Polygram.
    pub(crate) fn restore_backup(
        &mut self,
        ctx: &egui::Context,
        backup: &std::path::Path,
    ) -> Result<(), String> {
        self.restore_backup_with(ctx, backup, super::application::spawn_new_instance)
    }

    pub(crate) fn restore_backup_with(
        &mut self,
        ctx: &egui::Context,
        backup: &std::path::Path,
        spawn: impl FnOnce() -> std::io::Result<()>,
    ) -> Result<(), String> {
        persistence::replace_with_backup(self, backup)?;
        self.log_event(
            LogCategory::State,
            "workspace_restored_from_backup",
            None,
            format!("Карта восстановлена из копии {}", backup.display()),
            None,
            None,
            true,
        );
        match spawn() {
            Ok(()) => {
                Self::close_application(ctx);
                Ok(())
            }
            Err(error) => Err(format!(
                "Копия восстановлена на диске, но новый Polygram не запустился ({error}). \
                 Закройте Polygram и запустите снова: сохранение приостановлено, чтобы не затереть копию."
            )),
        }
    }
}

/// Рисует окно и модальное подтверждение восстановления.
pub(crate) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    if !app.backups_ui.open {
        return;
    }
    let theme = app.canvas.theme;
    let mut open = true;
    let mut make_backup = false;
    let mut open_folder = false;
    let mut refresh = false;
    let mut ask_restore: Option<BackupEntry> = None;
    let screen = ctx.viewport_rect();
    egui::Window::new("")
        .id(egui::Id::new("backups_window"))
        .title_bar(false)
        .frame(design::window_frame(&theme))
        .default_pos(egui::pos2(
            screen.center().x - 260.0,
            screen.top() + 80.0,
        ))
        .default_size(egui::vec2(520.0, 560.0))
        .resizable(true)
        .collapsible(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        design::window_title(ui, &theme, "Резервные копии");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if design::icon_button(ui, &theme, egui_lucide::Lucide::X, "Закрыть")
                                .clicked()
                            {
                                open = false;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    design::muted(
                        ui,
                        &theme,
                        "Копии делаются при каждом запуске, перед сохранением (не чаще раза в 5 минут, \
                         сразу — если карта резко уменьшилась) и перед восстановлением.",
                    );
                    design::mono(ui, &theme, app.persistence.backups.dir().display().to_string());
                    if persistence::is_frozen(app) {
                        ui.add_space(6.0);
                        design::label(
                            ui,
                            &theme,
                            "Сохранение приостановлено: восстановленная копия ждёт перезапуска.",
                        );
                    }
                    if let Some(error) = app.persistence.backups.last_error() {
                        ui.add_space(6.0);
                        design::label(ui, &theme, format!("Последняя ошибка копирования: {error}"));
                    }
                    if let Some(message) = &app.backups_ui.message {
                        ui.add_space(6.0);
                        design::label(ui, &theme, message.clone());
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        make_backup = design::primary_button(ui, &theme, "Сделать копию сейчас").clicked();
                        open_folder = design::secondary_button(ui, &theme, "Открыть папку").clicked();
                        refresh = design::secondary_button(ui, &theme, "Обновить").clicked();
                    });
                    ui.add_space(10.0);
                    if app.backups_ui.entries.is_empty() {
                        design::empty_state(ui, &theme, "Копий пока нет");
                        return;
                    }
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for entry in &app.backups_ui.entries {
                                design::panel_frame(&theme, false).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            design::label(
                                                ui,
                                                &theme,
                                                entry.created.format("%d.%m.%Y %H:%M:%S").to_string(),
                                            );
                                            design::muted(
                                                ui,
                                                &theme,
                                                format!(
                                                    "{} · {} КБ",
                                                    entry.kind.label(),
                                                    entry.size.div_ceil(1024)
                                                ),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if design::secondary_button(ui, &theme, "Восстановить")
                                                    .clicked()
                                                {
                                                    ask_restore = Some(entry.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                                ui.add_space(4.0);
                            }
                        });
                });
        });
    app.backups_ui.open = open;
    if refresh {
        let entries = app.persistence.backups.list();
        app.backups_ui.refresh(entries);
    }
    if open_folder {
        let dir = app.persistence.backups.dir().to_path_buf();
        let _ = std::fs::create_dir_all(&dir);
        if let Err(error) = std::process::Command::new("explorer").arg(&dir).spawn() {
            app.backups_ui.message = Some(format!("Не удалось открыть папку: {error}"));
        }
    }
    if make_backup {
        app.backups_ui.message = Some(match app.make_manual_backup() {
            Ok(Some(path)) => format!(
                "Копия создана: {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            Ok(None) => "Рабочий файл ещё не создан — копировать нечего.".to_owned(),
            Err(error) => format!("Копия не создана: {error}"),
        });
    }
    if ask_restore.is_some() {
        app.backups_ui.confirm_restore = ask_restore;
    }
    render_restore_confirmation(app, ctx);
}

fn render_restore_confirmation(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(entry) = app.backups_ui.confirm_restore.clone() else {
        return;
    };
    let theme = app.canvas.theme;
    let mut confirmed = false;
    let mut cancelled = false;
    egui::Modal::new(egui::Id::new("restore_backup_confirmation"))
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .frame(design::window_frame(&theme))
        .show(ctx, |ui| {
            ui.set_width(420.0);
            egui::Frame::new()
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    design::window_title(ui, &theme, "Восстановить карту из копии");
                    ui.add_space(12.0);
                    design::label(
                        ui,
                        &theme,
                        format!(
                            "Карта вернётся к состоянию от {} ({}). Текущее состояние сначала \
                             сохранится копией «Перед восстановлением», затем Polygram перезапустится.",
                            entry.created.format("%d.%m.%Y %H:%M:%S"),
                            entry.kind.label()
                        ),
                    );
                    ui.add_space(18.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        confirmed = design::primary_button(ui, &theme, "Восстановить").clicked();
                        cancelled = design::secondary_button(ui, &theme, "Отмена").clicked();
                    });
                });
        });
    if cancelled {
        app.backups_ui.confirm_restore = None;
    }
    if confirmed {
        app.backups_ui.confirm_restore = None;
        if let Err(error) = app.restore_backup(ctx, &entry.path) {
            app.backups_ui.message = Some(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::backups::BackupKind;
    use crate::app::persistence;
    use crate::app::test_support::{run_ui, test_app, viewport_input};

    #[test]
    fn restore_puts_backup_in_place_keeps_current_copy_and_freezes_saving() {
        let (mut app, directory) = test_app("backup_restore");
        let workspace = directory.join("workspace.json");
        app.apply_cmd(polygram_core::Command::AddObject {
            id: Some("old".to_owned()),
            name: "Старый".to_owned(),
            kind: polygram_core::NodeKind::Process,
            author: None,
            at: Some([0, 0]),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        });
        let old_backup = persistence::backup_now(&mut app, BackupKind::Manual)
            .expect("manual backup")
            .expect("backup path");
        app.apply_cmd(polygram_core::Command::AddObject {
            id: Some("new".to_owned()),
            name: "Новый".to_owned(),
            kind: polygram_core::NodeKind::Process,
            author: None,
            at: Some([40, 0]),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        });

        let context = egui::Context::default();
        let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        let mut spawned = false;
        let output = run_ui(&context, input, |ctx| {
            app.restore_backup_with(ctx, &old_backup, || {
                spawned = true;
                Ok(())
            })
            .expect("restore");
        });

        assert!(spawned);
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Close));
        let on_disk = std::fs::read_to_string(&workspace).expect("read workspace");
        assert!(on_disk.contains("Старый") && !on_disk.contains("Новый"));
        let kinds: Vec<BackupKind> = app
            .persistence
            .backups
            .list()
            .iter()
            .map(|entry| entry.kind)
            .collect();
        assert!(kinds.contains(&BackupKind::BeforeRestore));
        let pre_restore = app
            .persistence
            .backups
            .list()
            .into_iter()
            .find(|entry| entry.kind == BackupKind::BeforeRestore)
            .unwrap();
        assert!(std::fs::read_to_string(pre_restore.path)
            .unwrap()
            .contains("Новый"));
        assert!(
            persistence::save_now_result(&mut app).is_err(),
            "запись заморожена"
        );
        drop(app);
        let after_drop = std::fs::read_to_string(&workspace).expect("read workspace");
        assert!(!after_drop.contains("Новый"), "закрытие не затирает копию");
        std::fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn unreadable_backup_is_rejected_without_touching_workspace() {
        let (mut app, directory) = test_app("backup_restore_bad");
        persistence::save_now_result(&mut app).expect("save");
        let before = std::fs::read(directory.join("workspace.json")).unwrap();
        let bad = directory.join("bad.json");
        std::fs::write(&bad, b"not json").unwrap();
        let context = egui::Context::default();
        let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        let mut result = Ok(());
        run_ui(&context, input, |ctx| {
            result = app.restore_backup_with(ctx, &bad, || Ok(()));
        });
        assert!(result.is_err());
        assert_eq!(
            std::fs::read(directory.join("workspace.json")).unwrap(),
            before
        );
        assert!(!persistence::is_frozen(&app));
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove test directory");
    }

    fn rendered_text(output: &egui::FullOutput) -> String {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn window_lists_backups_and_asks_before_restore() {
        let (mut app, directory) = test_app("backup_window_render");
        persistence::backup_now(&mut app, BackupKind::Manual).expect("manual backup");
        app.open_backups_window();
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        let mut text = String::new();
        for _ in 0..2 {
            let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            let output = run_ui(&context, input, |ctx| super::render(&mut app, ctx));
            text = rendered_text(&output);
        }
        for expected in [
            "Резервные копии",
            "Сделать копию сейчас",
            "Вручную",
            "Восстановить",
        ] {
            assert!(text.contains(expected), "нет «{expected}»: {text}");
        }
        app.backups_ui.confirm_restore = app.backups_ui.entries.first().cloned();
        for _ in 0..2 {
            let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            let output = run_ui(&context, input, |ctx| super::render(&mut app, ctx));
            text = rendered_text(&output);
        }
        assert!(text.contains("Восстановить карту из копии"), "{text}");
        assert!(
            !persistence::is_frozen(&app),
            "без подтверждения ничего не меняется"
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove test directory");
    }
}

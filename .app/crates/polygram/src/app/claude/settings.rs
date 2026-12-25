//! Раздел «Claude Code» в настройках Отдела и Процесса.

use egui::Ui;

use super::ClaudeAccess;
use crate::app::sidebar::state::{NodeAgentConfig, NodeEntityKind};
use crate::app::{design, PolygramApp};

/// Возвращает `true`, если настройки чата изменились.
pub(crate) fn render(
    ui: &mut Ui,
    app: &mut PolygramApp,
    target_id: &str,
    config: &mut NodeAgentConfig,
) -> bool {
    let theme = app.canvas.theme;
    let before = config.claude.clone();
    ui.checkbox(&mut config.claude.enabled, "Отвечает Claude Code на этом компьютере");
    if !config.claude.enabled {
        return config.claude != before;
    }
    if !before.enabled {
        // Человек отвечает сам, поэтому Claude Code работает только за Агента.
        config.entity = NodeEntityKind::Agent;
    }
    ui.add_space(8.0);
    if design::secondary_button(ui, &theme, "Подключение Claude Code").clicked() {
        app.claude.open_connect();
    }
    let link = &mut config.claude;

    ui.add_space(10.0);
    design::muted(ui, &theme, "Папка, в которой работает Claude Code");
    if !link.folder.is_empty() {
        design::label(ui, &theme, &link.folder);
    }
    if design::secondary_button(ui, &theme, "Выбрать папку").clicked() {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let folder = folder.to_string_lossy().into_owned();
            if folder != link.folder {
                link.folder = folder;
                link.success = None;
            }
        }
    }

    ui.add_space(10.0);
    design::muted(ui, &theme, "Что разрешено");
    egui::ComboBox::from_id_salt(("claude_access", target_id))
        .selected_text(link.access.title())
        .width(320.0)
        .show_ui(ui, |ui| {
            for access in ClaudeAccess::ALL {
                ui.selectable_value(&mut link.access, access, access.title());
            }
        });
    if link.access == ClaudeAccess::Auto {
        design::muted(
            ui,
            &theme,
            "Опасные команды Claude Code отклоняет сам, но не все. Включайте только для папок, которым доверяете.",
        );
    }

    ui.add_space(10.0);
    if link.success.is_some() {
        design::muted(
            ui,
            &theme,
            "Каждый новый запуск начинается веткой от ответа, который последним отметили результатом.",
        );
        if design::secondary_button(ui, &theme, "Начинать с чистой сессии").clicked() {
            link.success = None;
        }
    } else {
        design::muted(
            ui,
            &theme,
            "Каждый запуск — новая сессия. Когда ответ отметят результатом, следующие начнутся веткой от него.",
        );
    }
    config.claude != before
}

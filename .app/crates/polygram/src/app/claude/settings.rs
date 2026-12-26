//! Раздел «Claude Code» в настройках Отдела и Процесса.

use egui::Ui;

use super::{ClaudeAccess, ClaudeLink};
use crate::app::sidebar::state::{NodeAgentConfig, NodeEntityKind};
use crate::app::{design, settings_window::Section, PolygramApp};

/// Возвращает `true`, если настройки чата изменились.
pub(crate) fn render(
    ui: &mut Ui,
    app: &mut PolygramApp,
    target_id: &str,
    config: &mut NodeAgentConfig,
) -> bool {
    let theme = app.canvas.theme;
    let before = config.claude.clone();
    ui.checkbox(&mut config.claude.enabled, "Отвечает Claude Code");
    if !config.claude.enabled {
        return config.claude != before;
    }
    if !before.enabled {
        // Человек отвечает сам, поэтому Claude Code работает только за Агента.
        config.entity = NodeEntityKind::Agent;
    }
    ui.add_space(8.0);
    let link = &mut config.claude;
    ui.radio_value(&mut link.server, false, "На этом компьютере");
    ui.radio_value(&mut link.server, true, "На сервере");
    ui.add_space(8.0);
    if link.server {
        render_server(ui, app, target_id, link);
    } else {
        render_here(ui, app, link);
    }
    if link.server != before.server {
        // Сессии одного компьютера на другом не открыть.
        link.success = None;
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

fn render_here(ui: &mut Ui, app: &mut PolygramApp, link: &mut ClaudeLink) {
    let theme = app.canvas.theme;
    if design::secondary_button(ui, &theme, "Вход в Claude Code").clicked() {
        app.open_settings(Section::Agents);
    }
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
}

fn render_server(ui: &mut Ui, app: &mut PolygramApp, target_id: &str, link: &mut ClaudeLink) {
    let theme = app.canvas.theme;
    let connected = app.claude.links.connected();
    let label = if connected { "Устройства" } else { "Подключить сервер" };
    if design::secondary_button(ui, &theme, label).clicked() {
        app.open_settings(Section::Devices);
    }
    if !connected {
        design::muted(ui, &theme, "Сервер ещё не подключён.");
        return;
    }
    ui.add_space(10.0);
    design::muted(ui, &theme, "Папка на сервере, в которой работает Claude Code");
    let Some(info) = &app.claude.links.info else {
        if !link.server_folder.is_empty() {
            design::label(ui, &theme, &link.server_folder);
        }
        if design::secondary_button(ui, &theme, "Показать папки сервера").clicked() {
            app.open_settings(Section::Devices);
        }
        return;
    };
    let before = link.server_folder.clone();
    egui::ComboBox::from_id_salt(("claude_server_folder", target_id))
        .selected_text(if before.is_empty() { "Выберите папку" } else { &before })
        .width(320.0)
        .show_ui(ui, |ui| {
            for folder in &info.folders {
                ui.selectable_value(&mut link.server_folder, folder.clone(), folder);
            }
        });
    if link.server_folder != before {
        link.success = None;
    }
    if link.access > info.access {
        design::muted(ui, &theme, format!("Сервер разрешает не больше, чем «{}».", info.access.title()));
    }
}

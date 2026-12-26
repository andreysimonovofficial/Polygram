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
        // На сервере агент работает с файлами, браузером и командами, личный компьютер по умолчанию только читает.
        if app.claude.links.work_server().is_some() {
            config.claude.access = ClaudeAccess::Auto;
        }
    }
    ui.add_space(8.0);
    let link = &mut config.claude;
    render_place(ui, app, link);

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
            "Новая задача от другого узла начинается от ответа, который последним отметили результатом.",
        );
        if design::secondary_button(ui, &theme, "Начинать с чистой сессии").clicked() {
            link.success = None;
        }
    } else {
        design::muted(
            ui,
            &theme,
            "Разговор продолжается, пока не нажата «Новая сессия». Когда ответ отметят результатом, от него начнутся задачи других узлов.",
        );
    }
    config.claude != before
}

/// Место одно для всех чатов и выбирается в «Устройствах», здесь — только своя папка.
fn render_place(ui: &mut Ui, app: &mut PolygramApp, link: &mut ClaudeLink) {
    let theme = app.canvas.theme;
    let server = app.claude.links.work_server();
    match &server {
        Some(server) if server.online => design::label(ui, &theme, format!("Работает на сервере {}", server.name)),
        Some(server) => design::label(ui, &theme, format!("Работает на сервере {}, он не в сети", server.name)),
        None => design::label(ui, &theme, "Работает на этом компьютере"),
    };
    ui.horizontal(|ui| {
        if design::secondary_button(ui, &theme, "Сменить место").clicked() {
            app.open_settings(Section::Devices);
        }
        if server.is_none() && design::secondary_button(ui, &theme, "Вход в Claude Code").clicked() {
            app.open_settings(Section::Agents);
        }
    });
    ui.add_space(10.0);
    design::muted(ui, &theme, "Папка");
    let folder = if server.is_some() { &mut link.server_folder } else { &mut link.folder };
    let before = folder.clone();
    if server.is_some() {
        ui.add(
            egui::TextEdit::singleline(folder)
                .hint_text("Обычная папка Polygram на сервере")
                .desired_width(f32::INFINITY),
        );
    } else {
        design::label(ui, &theme, if folder.is_empty() { "Обычная папка Polygram" } else { folder.as_str() });
        ui.horizontal(|ui| {
            if design::secondary_button(ui, &theme, "Другая папка").clicked() {
                if let Some(chosen) = rfd::FileDialog::new().pick_folder() {
                    *folder = chosen.to_string_lossy().into_owned();
                }
            }
            if !folder.is_empty() && design::secondary_button(ui, &theme, "Вернуть обычную").clicked() {
                folder.clear();
            }
        });
    }
    if *folder != before {
        link.success = None;
    }
}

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
                link.session.clear();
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

    if !link.folder.is_empty() {
        ui.add_space(10.0);
        design::muted(ui, &theme, "Сессия Claude Code");
        let known = &mut app.claude.sessions;
        if known.folder != link.folder {
            known.refresh(&link.folder);
        }
        let selected = if link.session.is_empty() {
            "Новая сессия".to_owned()
        } else {
            known
                .items
                .iter()
                .find(|session| session.id == link.session)
                .map_or_else(|| "Текущая сессия чата".to_owned(), |session| session.title.clone())
        };
        let list = egui::ComboBox::from_id_salt(("claude_session", target_id))
            .selected_text(selected)
            .width(440.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut link.session, String::new(), "Новая сессия");
                for session in &known.items {
                    ui.selectable_value(&mut link.session, session.id.clone(), &session.title);
                }
            });
        if list.response.clicked() {
            known.refresh(&link.folder);
        }
        if !link.session.is_empty() {
            design::muted(
                ui,
                &theme,
                "Чат продолжит эту сессию. Закройте её в других окнах, чтобы ответы не смешались.",
            );
        }
    }
    config.claude != before
}

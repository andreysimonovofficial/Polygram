//! Раздел «Claude Code» в настройках Отдела и Процесса.

use egui::Ui;

use super::{approval::render_access, ClaudeLink, Executor, ToolsView};
use crate::app::guide;
use crate::app::sidebar::state::{NodeAgentConfig, NodeEntityKind};
use crate::app::spending::{dollars, limit_field};
use crate::app::{design, settings_window::Section, PolygramApp};

/// Возвращает `true`, если настройки чата изменились.
pub(crate) fn render(
    ui: &mut Ui,
    app: &mut PolygramApp,
    target_id: &str,
    config: &mut NodeAgentConfig,
) -> bool {
    let before = config.claude.clone();
    let choice =
        crate::app::controls::checkbox(ui, &mut config.claude.enabled, "Агент выполняет задачи");
    guide::mark_response(ui, "setting:claude", &choice);
    if !config.claude.enabled {
        return config.claude != before;
    }
    if !before.enabled {
        // Человек отвечает сам, поэтому Claude Code работает только за Агента.
        // Новый агент везде начинает с «Только читать»: больше прав даёт человек.
        config.entity = NodeEntityKind::Agent;
    }
    ui.horizontal(|ui| {
        crate::app::design::muted(ui, &app.canvas.theme, "Исполнитель");
        crate::app::controls::choice(("agent_executor", target_id))
            .selected_text(config.claude.executor.title())
            .show_ui(ui, |ui| {
                for executor in [Executor::Claude, Executor::Codex] {
                    crate::app::controls::option(
                        ui,
                        &mut config.claude.executor,
                        executor,
                        executor.title(),
                    );
                }
            });
    });
    ui.add_space(8.0);
    let link = &mut config.claude;
    if link.executor == Executor::Claude {
        render_place(ui, app, link);
    }

    ui.add_space(8.0);
    render_access(ui, app, target_id, link);
    let theme = app.canvas.theme;
    if link.executor == Executor::Claude {
        ui.add_space(8.0);
        design::muted(ui, &theme, "Подключения Claude");
        let words = app.toolset_words(&app.toolset(target_id));
        design::label(ui, &theme, words);
        if crate::app::controls::plain(ui, "Выбрать инструменты").clicked() {
            app.sidebar.attach = Some(crate::app::sidebar::Attach::Tools(ToolsView::of(target_id)));
        }
        ui.add_space(8.0);
        design::muted(ui, &theme, "Предел расходов на день, $");
        limit_field(ui, target_id, &mut link.daily_limit);
        design::muted(
            ui,
            &theme,
            format!(
                "Сегодня потрачено {}, считая всё внутри.",
                dollars(app.spent_by(target_id))
            ),
        );
    } else {
        ui.add_space(8.0);
        design::muted(ui, &theme, "Подключение к карте Polygram работает через MCP. Собственные подключения Codex настраиваются в Codex CLI.");
        design::muted(ui, &theme, "Расходы Codex не входят в счётчик Polygram.");
    }

    config.claude != before
}

/// Место одно для всех чатов и выбирается в «Устройствах», здесь — только своя папка.
fn render_place(ui: &mut Ui, app: &mut PolygramApp, link: &mut ClaudeLink) {
    let theme = app.canvas.theme;
    let server = app.claude.links.work_server();
    match &server {
        Some(server) if server.online => {
            design::label(ui, &theme, format!("Работает на сервере {}", server.name))
        }
        Some(server) => design::label(
            ui,
            &theme,
            format!("Работает на сервере {}, он не в сети", server.name),
        ),
        None => design::label(ui, &theme, "Работает на этом компьютере"),
    };
    ui.horizontal(|ui| {
        if crate::app::controls::plain(ui, "Сменить место").clicked() {
            app.open_settings(Section::Devices);
        }
        if server.is_none() && crate::app::controls::plain(ui, "Аккаунт исполнителя").clicked()
        {
            app.open_settings(Section::Accounts);
        }
    });
    ui.add_space(8.0);
    design::muted(ui, &theme, "Папка");
    let folder = if server.is_some() {
        &mut link.server_folder
    } else {
        &mut link.folder
    };
    if server.is_some() {
        ui.add(crate::app::controls::field(folder).hint_text("Своя папка этого узла на сервере"));
    } else {
        design::label(
            ui,
            &theme,
            if folder.is_empty() {
                "Своя папка этого узла"
            } else {
                folder.as_str()
            },
        );
        ui.horizontal(|ui| {
            if crate::app::controls::plain(ui, "Другая папка").clicked() {
                if let Some(chosen) = rfd::FileDialog::new().pick_folder() {
                    *folder = chosen.to_string_lossy().into_owned();
                }
            }
            if !folder.is_empty() && crate::app::controls::plain(ui, "Вернуть обычную").clicked()
            {
                folder.clear();
            }
        });
    }
}

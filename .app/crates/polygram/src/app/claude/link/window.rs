//! Раздел настроек «Устройства»: аккаунт, список устройств и связь между ними.

use egui::Ui;
use egui_lucide::Lucide;
use polygram_canvas::Theme;

use super::{ClaudeLinks, Host};
use crate::app::claude::ClaudeAccess;
use crate::app::mcp::relay_bridge::Link;
use crate::app::{design, PolygramApp};

pub(crate) fn render(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    let links = &mut app.claude.links;
    let wanted = super::account::render(ui, &theme, links);
    if links.connected() {
        ui.add_space(28.0);
        design::section_title(ui, &theme, "Связанный сервер");
        render_laptop(ui, &theme, links);
    }
    if links.host.enabled && links.host.taken() {
        ui.add_space(28.0);
        design::section_title(ui, &theme, "Доступ к этому компьютеру");
        render_host(ui, &theme, &mut links.host);
    } else {
        // Запасной путь для тех, кто не входит в аккаунт.
        ui.add_space(20.0);
        egui::CollapsingHeader::new("Связать по коду, без аккаунта")
            .default_open(links.host.enabled)
            .show(ui, |ui| {
                if !links.connected() {
                    render_laptop(ui, &theme, links);
                    ui.add_space(12.0);
                }
                render_host(ui, &theme, &mut links.host);
            });
    }
    if let Some((server, folder)) = wanted {
        let request = serde_json::json!({ "server_id": server, "folder": folder });
        if let Err(error) = app.request_device_link(&request) {
            app.claude.links.account.notice = error;
        }
    }
}

pub(super) fn status(ui: &mut Ui, theme: &Theme, ready: bool, text: &str) {
    ui.horizontal(|ui| {
        design::status_dot(ui, if ready { theme.status_running } else { theme.status_deficit });
        design::label(ui, theme, text);
    });
}

fn render_laptop(ui: &mut Ui, theme: &Theme, links: &mut ClaudeLinks) {
    let waiting = links.waiting.is_some();
    if !links.connected() {
        design::muted(
            ui,
            theme,
            "Здесь вставьте код с другого компьютера или, наоборот, создайте код для него.",
        );
        ui.add_space(6.0);
        ui.add(
            egui::TextEdit::singleline(&mut links.code_input)
                .password(true)
                .hint_text("Код с сервера")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(6.0);
        ui.add_enabled_ui(!waiting && !links.code_input.trim().is_empty(), |ui| {
            if design::primary_button(ui, theme, if waiting { "Подключаюсь…" } else { "Подключить" }).clicked() {
                links.pair();
            }
        });
    } else {
        match (&links.info, waiting) {
            (_, true) => {
                design::label(ui, theme, "Проверяю связь…");
            }
            (Some(info), _) => {
                status(ui, theme, true, "Сервер на связи");
                let text = if info.folders.is_empty() {
                    "Папки ещё не разрешены: добавьте их на сервере.".to_owned()
                } else {
                    format!("Папки: {}. Разрешено: {}.", info.folders.join(", "), info.access.title().to_lowercase())
                };
                design::muted(ui, theme, text);
                design::muted(ui, theme, "Сервер выбирают в настройках Отдела или Процесса.");
            }
            (None, _) => status(ui, theme, false, "Сервер не отвечает"),
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!waiting, |ui| {
                if design::secondary_button(ui, theme, "Проверить").clicked() {
                    links.check();
                }
            });
            if design::secondary_button(ui, theme, "Отключиться").clicked() {
                links.forget();
            }
        });
    }
    if !links.notice.is_empty() {
        ui.add_space(6.0);
        design::label(ui, theme, &links.notice);
    }
}

fn render_host(ui: &mut Ui, theme: &Theme, host: &mut Host) {
    let mut enabled = host.enabled;
    if ui.checkbox(&mut enabled, "Разрешить работу на этом компьютере с другого устройства").changed() {
        if enabled {
            host.turn_on(&ui.ctx().clone());
        } else {
            host.turn_off();
        }
    }
    if host.enabled {
        render_allowed(ui, theme, host);
    }
    if !host.notice.is_empty() {
        ui.add_space(6.0);
        design::label(ui, theme, &host.notice);
    }
}

fn render_allowed(ui: &mut Ui, theme: &Theme, host: &mut Host) {
    match host.link() {
        Link::Connected => status(ui, theme, true, "На связи"),
        Link::Replaced => status(ui, theme, false, "С этим кодом работает другой Polygram. Создайте новый код."),
        Link::Connecting => status(ui, theme, false, "Подключаюсь…"),
        Link::Off | Link::Offline => status(ui, theme, false, "Нет связи. Восстановится сама, когда появится интернет."),
    }
    ui.add_space(8.0);

    let paired = host.secret.as_ref().is_some_and(|secret| secret.device.is_some());
    if paired {
        design::label(ui, theme, "Связан с одним Вашим устройством. Другие подключиться не могут.");
        if design::secondary_button(ui, theme, "Отключить это устройство").clicked() {
            host.new_code(&ui.ctx().clone());
        }
    } else if let Some(left) = host.pairing_left() {
        design::label(ui, theme, format!("Код действует ещё {} мин и подключает один ноутбук.", left.as_secs() / 60 + 1));
        if design::primary_button(ui, theme, "Скопировать код").clicked() {
            if let Some(secret) = &host.secret {
                ui.ctx().copy_text(secret.code_text());
                host.notice = "Код скопирован. Перенесите его только на свой ноутбук.".to_owned();
            }
        }
    } else {
        design::label(ui, theme, "Код устарел, ноутбук не подключён.");
        if design::primary_button(ui, theme, "Создать код").clicked() {
            host.new_code(&ui.ctx().clone());
        }
    }

    ui.add_space(12.0);
    design::muted(ui, theme, "Доступные папки");
    let mut removed = None;
    for (index, folder) in host.settings.folders.iter().enumerate() {
        ui.horizontal(|ui| {
            design::label(ui, theme, folder);
            if design::icon_button(ui, theme, Lucide::X, "Убрать папку").clicked() {
                removed = Some(index);
            }
        });
    }
    let before = host.settings.access;
    let mut changed = removed.is_some();
    if let Some(index) = removed {
        host.settings.folders.remove(index);
    }
    if design::secondary_button(ui, theme, "Добавить папку").clicked() {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let folder = folder.to_string_lossy().into_owned();
            if !host.settings.folders.contains(&folder) {
                host.settings.folders.push(folder);
                changed = true;
            }
        }
    }
    ui.add_space(10.0);
    design::muted(ui, theme, "Что разрешено");
    egui::ComboBox::from_id_salt("claude_server_access")
        .selected_text(before.title())
        .width(320.0)
        .show_ui(ui, |ui| {
            for access in ClaudeAccess::ALL {
                ui.selectable_value(&mut host.settings.access, access, access.title());
            }
        });
    if changed || before != host.settings.access {
        host.save_settings();
    }
    design::muted(
        ui,
        theme,
        "Polygram здесь должен быть открыт. Сообщения зашифрованы между устройствами.",
    );
}

//! Раздел настроек «Устройства»: вход, список, галочка «Это сервер» и где работают агенты.

use egui::Ui;
use egui_lucide::Lucide;
use polygram_canvas::Theme;

use super::{account::Account, client::Newcomer, drive::render_drive_row, ClaudeLinks};
use crate::app::accounts::choice;
use crate::app::guide;
use crate::app::{design, settings_window::Section, PolygramApp};

pub(crate) fn render(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    let links = &mut app.claude.links;
    if links.account.signed_in() {
        render_list(ui, &theme, links);
        ui.add_space(24.0);
        render_server(ui, &theme, links);
        let before = links.work_server().is_some();
        render_place(ui, &theme, links);
        let here = before && links.work_server().is_none();
        if here {
            app.run_waiting_here(None);
        }
    } else {
        render_sign_in(ui, &theme, links);
    }
    let links = &app.claude.links;
    for notice in [&links.account.notice, &links.host.notice, &links.map.notice] {
        if !notice.is_empty() {
            ui.add_space(8.0);
            design::label(ui, &theme, notice);
        }
    }
}

/// Карточка раздела «Аккаунты»: вход через Google и отдельное разрешение на Диск.
pub(crate) fn render_account(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    design::section_title(ui, &theme, "Аккаунт Polygram");
    ui.add_space(8.0);
    let account = &mut app.claude.links.account;
    if account.signed_in() {
        let email = account
            .listing
            .as_ref()
            .map_or("Вход выполнен", |listing| {
                listing.email.as_str()
            })
            .to_owned();
        let mut devices = false;
        choice(
            ui,
            &theme,
            &email,
            "Одна карта на Ваших компьютерах, доступ агентов и зашифрованные копии",
            false,
            |ui| {
                devices = crate::app::controls::plain(ui, "Устройства").clicked();
                if account.listing.is_some()
                    && !account.leaving
                    && crate::app::controls::plain(ui, "Выйти").clicked()
                {
                    account.leaving = true;
                }
            },
        );
        if account.leaving {
            render_leaving(ui, &theme, account);
        }
        ui.add_space(12.0);
        render_drive_row(app, ui);
        if devices {
            app.open_settings(Section::Devices);
        }
    } else if account.signing_in() {
        render_sign_in(ui, &theme, &mut app.claude.links);
    } else {
        choice(
            ui,
            &theme,
            "Google",
            "Одна карта на Ваших компьютерах, доступ агентов и зашифрованные копии",
            false,
            |ui| {
                if crate::app::controls::plain(ui, "Войти через Google").clicked() {
                    account.sign_in();
                }
            },
        );
        design::muted(ui, &theme, "Можно позже: карта работает и без аккаунта.");
    }
    let notice = &app.claude.links.account.notice;
    if !notice.is_empty() {
        ui.add_space(8.0);
        design::label(ui, &theme, notice);
    }
}

fn render_leaving(ui: &mut Ui, theme: &Theme, account: &mut Account) {
    ui.add_space(8.0);
    design::label(ui, theme, "Выйти на этом компьютере? Карта и заметки останутся здесь, но перестанут сверяться с другими Вашими компьютерами.");
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if crate::app::controls::main(ui, "Остаться").clicked() {
            account.leaving = false;
        }
        let free = !account.busy();
        if ui
            .add_enabled_ui(free, |ui| crate::app::controls::plain(ui, "Выйти"))
            .inner
            .clicked()
        {
            if let Some(me) = account.listing.as_ref().map(|listing| listing.me.clone()) {
                account.change(move |api| api.remove(&me));
            }
        }
    });
}

fn render_sign_in(ui: &mut Ui, theme: &Theme, links: &mut ClaudeLinks) {
    if links.account.signing_in() {
        design::label(ui, theme, "Завершите вход в браузере.");
        ui.add_space(8.0);
        if crate::app::controls::plain(ui, "Отмена").clicked() {
            links.account.cancel_sign_in();
        }
        return;
    }
    design::label(
        ui,
        theme,
        "Войдите на каждом своём компьютере. Они сами найдут друг друга.",
    );
    ui.add_space(8.0);
    if crate::app::controls::main(ui, "Войти через Google").clicked() {
        links.account.sign_in();
    }
}

fn render_list(ui: &mut Ui, theme: &Theme, links: &mut ClaudeLinks) {
    let Some(listing) = links.account.listing.clone() else {
        design::label(ui, theme, "Получаю список устройств…");
        return;
    };
    design::muted(ui, theme, &listing.email);
    ui.add_space(4.0);
    let busy = links.account.busy();
    for device in &listing.devices {
        ui.push_id(&device.id, |ui| {
            let row = egui::vec2(ui.available_width(), 34.0);
            ui.allocate_ui_with_layout(
                row,
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if !device.online {
                        design::status_dot(ui, theme.status_deficit);
                    }
                    design::label(ui, theme, &device.name);
                    let notes: Vec<&str> = [
                        (device.id == listing.me, "этот компьютер"),
                        (device.server, "сервер"),
                        (!device.online, "не в сети"),
                    ]
                    .into_iter()
                    .filter_map(|(shown, note)| shown.then_some(note))
                    .collect();
                    design::muted(ui, theme, notes.join(", "));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            if crate::app::controls::icon(ui, Lucide::X, "Убрать из аккаунта")
                                .clicked()
                            {
                                let id = device.id.clone();
                                links.account.change(move |api| api.remove(&id));
                            }
                        });
                        if links.host.waiting.iter().any(|known| known.id == device.id)
                            && crate::app::controls::plain(ui, "Это мой компьютер").clicked()
                        {
                            links.host.approve(&device.id);
                        }
                    });
                },
            );
        });
    }
}

fn render_server(ui: &mut Ui, theme: &Theme, links: &mut ClaudeLinks) {
    let mut server = links.host.settings.server;
    if crate::app::controls::checkbox(ui, &mut server, "Этот компьютер — сервер").changed()
    {
        links.set_server(server);
    }
    design::muted(
        ui,
        theme,
        "Агенты с других Ваших устройств работают на нём: открывают файлы и выполняют команды. Включается вместе с Windows.",
    );
}

/// Выбор виден, только когда есть из чего выбирать.
fn render_place(ui: &mut Ui, theme: &Theme, links: &mut ClaudeLinks) {
    let Some(listing) = &links.account.listing else {
        return;
    };
    let servers: Vec<_> = listing
        .devices
        .iter()
        .filter(|device| device.server && device.id != listing.me)
        .cloned()
        .collect();
    if servers.is_empty() {
        return;
    }
    if let Some(server) = links.server() {
        ui.add_space(12.0);
        let state = if links.account.lost() {
            "Соединение прервано. Работайте как обычно: правки карты отправятся сами."
        } else if !server.online {
            "Сервер не в сети. Работайте как обычно: правки карты отправятся сами."
        } else if links.map.synced {
            "Карта одна на всех Ваших компьютерах и сейчас совпадает."
        } else {
            "Сверяю карту с сервером…"
        };
        design::muted(ui, theme, state);
    }
    ui.add_space(24.0);
    design::section_title(ui, theme, "Где работают агенты");
    let chosen = links.work_server();
    let top = ui.next_widget_position();
    let mut place = None;
    for device in &servers {
        let here = chosen.as_ref().is_some_and(|server| server.id == device.id);
        if crate::app::controls::radio(ui, here, format!("На сервере {}", device.name)) {
            place = Some(Some(Newcomer {
                id: device.id.clone(),
                name: device.name.clone(),
            }));
        }
    }
    if crate::app::controls::radio(ui, chosen.is_none(), "На этом компьютере") {
        place = Some(None);
    }
    guide::mark(
        ui,
        "setting:workplace",
        egui::Rect::from_min_max(
            top,
            egui::pos2(ui.max_rect().right(), ui.next_widget_position().y),
        ),
    );
    if let Some(server) = &chosen {
        ui.add_space(4.0);
        if links.account.lost() {
            design::muted(ui, theme, "Соединение прервано. Задачи подождут или выполнятся здесь, если выберете этот компьютер.");
        } else if !server.online {
            design::muted(ui, theme, "Сервер не в сети. Задачи подождут его или выполнятся здесь, если выберете этот компьютер.");
        } else if links.ready() {
            design::muted(ui, theme, "Всё готово: отдельно ничего связывать не нужно.");
        } else if links.problem.is_empty() {
            design::muted(ui, theme, "Соединяюсь…");
        } else {
            design::muted(ui, theme, &links.problem);
        }
    }
    if let Some(place) = place {
        links.choose(place);
    }
}

/// Третий и следующие компьютеры владелец узнаёт сам: украденного входа в Google мало для доступа к серверу.
pub(crate) fn render_confirmation(app: &mut PolygramApp, ctx: &egui::Context) {
    let theme = app.canvas.theme;
    let links = &mut app.claude.links;
    let Some(device) = links
        .info
        .as_ref()
        .and_then(|info| info.waiting.first())
        .cloned()
    else {
        return;
    };
    let mut mine = None;
    egui::Modal::new(egui::Id::new("account_new_computer"))
        .backdrop_color(egui::Color32::from_black_alpha(
            polygram_canvas::modal::MODAL_OVERLAY_ALPHA,
        ))
        .frame(design::window_frame(&theme))
        .show(ctx, |ui| {
            ui.set_width(460.0);
            egui::Frame::new()
                .inner_margin(egui::Margin::same(24))
                .show(ui, |ui| {
                    design::window_title(ui, &theme, "Это Ваш компьютер?");
                    ui.add_space(12.0);
                    let text = format!(
                        "«{}» вошёл в Ваш аккаунт и хочет работать на сервере.",
                        device.name
                    );
                    ui.add(egui::Label::new(text).wrap());
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if crate::app::controls::main(ui, "Да, это мой").clicked() {
                            mine = Some(true);
                        }
                        if crate::app::controls::plain(ui, "Нет, отключить").clicked() {
                            mine = Some(false);
                        }
                    });
                });
        });
    match mine {
        Some(true) => links.approve(device.id),
        Some(false) => {
            if let Some(info) = &mut links.info {
                info.waiting.clear();
            }
            links.account.change(move |api| api.remove(&device.id));
        }
        None => {}
    }
}

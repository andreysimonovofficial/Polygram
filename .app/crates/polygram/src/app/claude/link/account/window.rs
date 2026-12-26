//! Вход, список устройств и окно «Связать устройства?».

use egui::{Margin, Ui};
use egui_lucide::Lucide;
use polygram_canvas::Theme;

use super::super::window::status;
use super::super::ClaudeLinks;
use super::Host;
use crate::app::claude::ClaudeAccess;
use crate::app::{design, PolygramApp};

/// Черновик связи, которую человек начинает сам.
#[derive(Clone, Default)]
struct Draft {
    server: String,
    folder: String,
}

/// Возвращает устройство и папку, если человек попросил связь.
pub(in crate::app::claude::link) fn render(ui: &mut Ui, theme: &Theme, links: &mut ClaudeLinks) -> Option<(String, String)> {
    design::section_title(ui, theme, "Аккаунт");
    let mut wanted = None;
    if links.account.key.is_none() && links.account.listing.is_none() {
        if links.account.signing_in.is_some() {
            design::label(ui, theme, "Завершите вход в браузере.");
            if design::secondary_button(ui, theme, "Отмена").clicked() {
                links.account.cancel_sign_in();
            }
        } else {
            design::label(ui, theme, "Войдите на каждом своём компьютере — и их можно будет связать.");
            ui.add_space(6.0);
            if design::primary_button(ui, theme, "Войти через Google").clicked() {
                links.account.sign_in();
            }
        }
    } else {
        wanted = render_devices(ui, theme, links);
        render_waiting(ui, theme, &mut links.host);
    }
    if !links.account.notice.is_empty() {
        ui.add_space(6.0);
        design::label(ui, theme, &links.account.notice);
    }
    wanted
}

fn render_devices(ui: &mut Ui, theme: &Theme, links: &mut ClaudeLinks) -> Option<(String, String)> {
    let Some(listing) = links.account.listing.clone() else {
        design::label(ui, theme, "Получаю список устройств…");
        return None;
    };
    design::muted(ui, theme, &listing.email);
    let draft_id = egui::Id::new("account_link_draft");
    let mut draft: Draft = ui.data(|data| data.get_temp(draft_id)).unwrap_or_default();
    let (mut removed, mut wanted) = (None, None);
    let busy = links.account.waiting.is_some() || links.account.request.is_some();
    for device in &listing.devices {
        let me = device.id == listing.me;
        let linked = links.account.server.as_deref() == Some(&device.id) || links.host.settings.linked_device == device.id;
        ui.push_id(&device.id, |ui| {
            let row = egui::vec2(ui.available_width(), 34.0);
            ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                design::status_dot(ui, if device.online { theme.status_running } else { theme.status_deficit });
                design::label(ui, theme, &device.name);
                let mut notes = vec![if device.server { "сервер" } else { "личный" }];
                if me {
                    notes.push("этот компьютер");
                }
                if linked {
                    notes.push("связан");
                }
                if !device.online {
                    notes.push("не в сети");
                }
                design::muted(ui, theme, notes.join(", "));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if design::icon_button(ui, theme, Lucide::X, "Отключить устройство").clicked() {
                            removed = Some(device.id.clone());
                        }
                        let can_link = !me && device.online && (linked || !links.connected());
                        if can_link && design::secondary_button(ui, theme, "Связать").clicked() {
                            draft.server.clone_from(&device.id);
                        }
                    });
                });
            });
            if draft.server == device.id && !me {
                ui.add(
                    egui::TextEdit::singleline(&mut draft.folder)
                        .hint_text("Папка на этом устройстве, например C:\\Dev\\Проект")
                        .desired_width(f32::INFINITY),
                );
                ui.add_enabled_ui(!busy && !draft.folder.trim().is_empty(), |ui| {
                    if design::primary_button(ui, theme, "Дальше").clicked() {
                        wanted = Some((draft.server.clone(), draft.folder.clone()));
                        // Папка остаётся: после ошибки её не нужно вводить заново.
                        draft.server.clear();
                    }
                });
            }
        });
    }
    ui.data_mut(|data| data.insert_temp(draft_id, draft));
    if let Some(id) = removed {
        links.account.change(move |api| api.remove(&id));
    }
    wanted
}

/// Что видно на сервере: число сверки до нажатия на ноутбуке и сколько ещё открыта первая связь.
fn render_waiting(ui: &mut Ui, theme: &Theme, host: &mut Host) {
    if let Some((name, number)) = &host.linked {
        ui.add_space(8.0);
        design::label(ui, theme, format!("«{name}»: число сверки {number}. На том устройстве должно быть такое же."));
    }
    if !host.taken() {
        ui.add_space(8.0);
        match host.first_link_left() {
            Some(left) => {
                design::muted(ui, theme, format!("Другое Ваше устройство может связаться с этим ещё {} мин.", left.as_secs() / 60 + 1));
            }
            None => {
                if design::secondary_button(ui, theme, "Разрешить связь на 15 минут").clicked() {
                    host.wait_for_first_link();
                }
            }
        }
    }
}

/// Вопрос на самом сервере при первой связи.
fn render_server_question(ctx: &egui::Context, theme: &Theme, host: &mut Host) {
    let Some(asking) = host.asking() else { return };
    let mut choice = None;
    modal(ctx, theme, "account_server_question", "Разрешить связь?", |ui| {
        rows(ui, theme, &[
            ("Просит", &asking.name),
            ("Папка", &asking.folder),
            ("Доступ", asking.access.title()),
            ("Сверка", &asking.number),
        ]);
        ui.add_space(8.0);
        design::muted(ui, theme, "Разрешайте, только если на ноутбуке то же число сверки.");
        if asking.access != ClaudeAccess::Read {
            status(ui, theme, false, "Claude Code сможет менять файлы в этой папке.");
        }
        choice = buttons(ui, theme, ("Отказать", "Разрешить"), true);
    });
    if let Some(agreed) = choice {
        host.decide(agreed);
    }
}

fn modal(ctx: &egui::Context, theme: &Theme, id: &str, title: &str, contents: impl FnOnce(&mut Ui)) {
    egui::Modal::new(egui::Id::new(id))
        .backdrop_color(egui::Color32::from_black_alpha(polygram_canvas::modal::MODAL_OVERLAY_ALPHA))
        .frame(design::window_frame(theme))
        .show(ctx, |ui| {
            ui.set_width(460.0);
            egui::Frame::new().inner_margin(Margin::same(20)).show(ui, |ui| {
                design::window_title(ui, theme, title);
                ui.add_space(12.0);
                contents(ui);
            });
        });
}

fn rows(ui: &mut Ui, theme: &Theme, rows: &[(&str, &str)]) {
    egui::Grid::new("account_link_rows").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
        for (name, value) in rows.iter().filter(|(_, value)| !value.is_empty()) {
            design::muted(ui, theme, *name);
            ui.add(egui::Label::new(*value).wrap());
            ui.end_row();
        }
    });
}

/// `Some(true)` — согласие, `Some(false)` — отказ.
fn buttons(ui: &mut Ui, theme: &Theme, (no, yes): (&str, &str), ready: bool) -> Option<bool> {
    let mut choice = None;
    ui.add_space(18.0);
    // Высота ряда задана: иначе он занимает всё свободное место и раздувает окно.
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 32.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_enabled_ui(ready, |ui| {
            if design::primary_button(ui, theme, yes).clicked() {
                choice = Some(true);
            }
        });
        if design::secondary_button(ui, theme, no).clicked() {
            choice = Some(false);
        }
    });
    choice
}

/// Почему связь не создана. Остаётся на экране, пока человек не закроет.
fn render_failure(ctx: &egui::Context, theme: &Theme, failure: &mut Option<String>) {
    let Some(error) = failure.as_deref() else { return };
    let mut close = false;
    modal(ctx, theme, "account_link_failure", "Связь не создана", |ui| {
        ui.add(egui::Label::new(error).wrap());
        ui.add_space(18.0);
        close = design::primary_button(ui, theme, "Понятно").clicked();
    });
    if close {
        *failure = None;
    }
}

/// Последнее слово человека: настоящие имена, полный путь и доступ, а не слова агента.
pub(crate) fn render_confirmation(app: &mut PolygramApp, ctx: &egui::Context) {
    let theme = app.canvas.theme;
    let links = &mut app.claude.links;
    render_server_question(ctx, &theme, &mut links.host);
    render_failure(ctx, &theme, &mut links.account.failure);
    let me = links.account.listing.as_ref().and_then(|listing| links.account.device(&listing.me)).map(|device| device.name.clone());
    let Some(request) = &links.account.request else { return };
    let mut choice = None;
    modal(ctx, &theme, "account_link_confirmation", "Связать устройства?", |ui| {
        let number = match (&request.linked, request.ready) {
            (Some(linked), _) => linked.number.as_str(),
            (None, true) => "",
            (None, false) => "получаю…",
        };
        rows(ui, &theme, &[
            ("Откуда", me.as_deref().unwrap_or("Этот компьютер")),
            ("Куда", &request.server.name),
            ("Папка", &request.folder),
            ("Доступ", request.access.title()),
            ("Сверка", number),
        ]);
        ui.add_space(8.0);
        let sent = request.ready && request.waiting.is_some();
        if request.linked.is_some() {
            let hint = if sent {
                "Теперь на сервере сверьте число и нажмите «Разрешить»."
            } else {
                "После «Связать» нужно один раз нажать «Разрешить» на сервере."
            };
            design::muted(ui, &theme, hint);
        }
        if request.access != ClaudeAccess::Read {
            status(ui, &theme, false, "Claude Code сможет менять файлы в этой папке.");
        }
        choice = buttons(ui, &theme, ("Отмена", "Связать"), request.ready && !sent);
    });
    match choice {
        Some(true) => links.confirm_link(),
        Some(false) => links.account.cancel_request("Человек отклонил связь; ничего не изменено"),
        None => {}
    }
}

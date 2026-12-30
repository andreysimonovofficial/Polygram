//! Список подключений, выбор нового сервиса и вопрос перед отключением.

use crate::app::controls;
use chrono::{DateTime, Utc};
use egui::{Align, Layout, Margin, Ui};
use polygram_canvas::modal::{MODAL_BORDER, MODAL_INPUT_BG, MODAL_TEXT, MODAL_TEXT_MUTED};

use super::{footer, source_name, Step};
use crate::app::design;
use crate::app::interaction::metric::kit;
use crate::app::sidebar::{result_report::with_unit, style};
use crate::app::sources::catalog::{explain, needs_key, Service};
use crate::app::sources::editor::SourceDraft;
use crate::app::sources::model::{AuthMode, SourceConfig};
use crate::app::PolygramApp;

pub(super) fn render(ui: &mut Ui, app: &mut PolygramApp, next: &mut Option<Step>) {
    let sources = app.sources.registry().sources().to_vec();
    kit::note(
        ui,
        if sources.is_empty() {
            "Подключите сервис, и показатели будут получать значения сами: деньги, просмотры, подписчики."
        } else {
            "Отсюда показатели получают значения сами"
        },
    );
    for source in &sources {
        let (text, trouble) = state(app, source);
        egui::Frame::new()
            .fill(MODAL_INPUT_BG)
            .stroke(egui::Stroke::new(1.0, MODAL_BORDER))
            .corner_radius(4.0)
            .inner_margin(Margin::symmetric(12, 12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::hover());
                    design::paint_icon(
                        ui,
                        rect,
                        design::source_icon(&source.icon),
                        MODAL_TEXT_MUTED,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if source.deleted {
                            if controls::plain(ui, "Вернуть").clicked() {
                                app.sources.registry_mut().set_deleted(&source.id, false);
                                app.sources.refresh_source(&source.id, false);
                            }
                            if controls::plain(ui, "Удалить").clicked() {
                                *next = Some(Step::Remove(source.id.clone()));
                            }
                        } else if entrance(source) {
                            let label = if source.auth_mode == AuthMode::OAuth2Refresh {
                                "Войти"
                            } else {
                                "Новый ключ"
                            };
                            if controls::main(ui, label).clicked() {
                                app.sources.edit_source(&source.id);
                                *next = Some(Step::Connect);
                            }
                        } else if controls::plain(ui, "Открыть").clicked() {
                            *next = Some(Step::Values(source.id.clone()));
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let name = egui::RichText::new(source_name(source))
                                .font(style::semibold(14.0))
                                .color(MODAL_TEXT);
                            ui.add(egui::Label::new(name).truncate());
                            let color = if trouble {
                                style::LIVE_RED
                            } else {
                                MODAL_TEXT_MUTED
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text)
                                        .font(style::regular(12.0))
                                        .color(color),
                                )
                                .truncate(),
                            );
                        });
                    });
                });
            });
    }
    footer(ui, |ui| {
        if controls::main(ui, "Подключить").clicked() {
            *next = Some(Step::New);
        }
    });
}

/// Без нового ключа или входа подключение не заработает.
fn entrance(source: &SourceConfig) -> bool {
    let no_entry = source.auth_mode == AuthMode::OAuth2Refresh && source.auth_secret_ref.is_empty();
    no_entry || source.last_error.as_deref().is_some_and(needs_key)
}

/// Строка под названием и признак сбоя.
fn state(app: &PolygramApp, source: &SourceConfig) -> (String, bool) {
    if source.deleted {
        return (
            "Отключено. Последние значения остались на карте".to_owned(),
            false,
        );
    }
    if app.sources.is_in_flight(&source.id) {
        return ("Обновляю…".to_owned(), false);
    }
    if let Some(error) = &source.last_error {
        return (explain(error), true);
    }
    if entrance(source) {
        return ("Нужно войти".to_owned(), true);
    }
    let mut text = source.last_sync.map_or_else(
        || "Ещё не обновлялось".to_owned(),
        |time| format!("Обновлено {}", ago(time, Utc::now())),
    );
    let shown: Vec<_> = source
        .metrics
        .iter()
        .filter(|metric| !metric.bindings.is_empty())
        .take(3)
        .map(|metric| format!("{} {}", metric.name, with_unit(&metric.value, &metric.unit)))
        .collect();
    if !shown.is_empty() {
        text = format!("{text} · {}", shown.join(", "));
    }
    (text, false)
}

pub(super) fn ago(time: DateTime<Utc>, now: DateTime<Utc>) -> String {
    match now.signed_duration_since(time).num_minutes() {
        ..1 => "только что".to_owned(),
        minutes @ 1..60 => format!("{minutes} мин назад"),
        minutes @ 60..1440 => format!("{} ч назад", minutes / 60),
        _ => time
            .with_timezone(&chrono::Local)
            .format("%d.%m.%Y в %H:%M")
            .to_string(),
    }
}

/// Любой сервис по названию. Готовые ниже открываются сразу.
fn render_search(ui: &mut Ui, app: &mut PolygramApp, next: &mut Option<Step>) {
    if let Some(finder) = &app.sources.ui.finder {
        let mut stop = false;
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                egui::RichText::new(format!("Поли ищет, как подключить {}", finder.name))
                    .font(style::regular(14.0))
                    .color(MODAL_TEXT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                stop = controls::plain(ui, "Отмена").clicked()
            });
        });
        kit::note(
            ui,
            "Обычно это занимает около минуты. Окно можно закрыть: найденное дождётся Вас здесь.",
        );
        if stop {
            app.sources.ui.finder = None;
        }
        return;
    }
    let mut go = false;
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), controls::HEIGHT),
        Layout::right_to_left(Align::Center),
        |ui| {
            go = controls::main(ui, "Найти").clicked();
            let field = controls::field(&mut app.sources.ui.wanted)
                .hint_text("Название сервиса, например Vimeo");
            let field = ui.add_sized(ui.available_size(), field);
            go |= field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        },
    );
    if go && !app.sources.ui.wanted.trim().is_empty() {
        let name = std::mem::take(&mut app.sources.ui.wanted);
        app.find_service(&name);
        *next = app.sources.ui.window.clone();
    }
    if let Some(error) = &app.sources.ui.error {
        super::problem(ui, error);
    }
}

pub(super) fn render_new(ui: &mut Ui, app: &mut PolygramApp, next: &mut Option<Step>) {
    render_search(ui, app, next);
    kit::heading(ui, "Готовые");
    let gap = 8.0;
    let size = egui::vec2((ui.available_width() - gap) / 2.0, 48.0);
    ui.spacing_mut().item_spacing = egui::Vec2::splat(gap);
    for pair in Service::ALL.chunks(2) {
        ui.horizontal(|ui| {
            for service in pair {
                let name = if *service == Service::Other {
                    "По ссылке"
                } else {
                    service.name()
                };
                if controls::tile(ui, service.icon(), name, false, size).clicked() {
                    app.sources.ui.editor = Some(SourceDraft::new(service.config()));
                    *next = Some(Step::Connect);
                }
            }
        });
    }
    kit::note(ui, "Или просто скажите Поли: «Подключи Vimeo»");
}

pub(super) fn render_remove(ui: &mut Ui, app: &mut PolygramApp, id: &str, next: &mut Option<Step>) {
    let Some(deleted) = app.sources.registry().get(id).map(|source| source.deleted) else {
        return;
    };
    let (question, action) = if deleted {
        ("Удалить подключение и его историю? Вернуть их будет нельзя. Значения на карте останутся.", "Удалить")
    } else {
        ("Отключить? Новые значения приходить не будут, последние останутся на карте. Подключение можно вернуть.", "Отключить")
    };
    ui.label(
        egui::RichText::new(question)
            .font(style::regular(14.0))
            .color(MODAL_TEXT),
    );
    footer(ui, |ui| {
        if controls::main(ui, action).clicked() {
            if deleted {
                app.sources.registry_mut().remove_source(id);
            } else {
                app.sources.registry_mut().set_deleted(id, true);
            }
            *next = Some(Step::List);
        }
        if controls::plain(ui, "Отмена").clicked() {
            *next = Some(Step::List);
        }
    });
}

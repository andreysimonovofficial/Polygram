//! Экран подключения: ключ, вход через Google или ссылка. Технические поля спрятаны.

use crate::app::controls;
use egui::Ui;
use polygram_canvas::modal::MODAL_TEXT;

use super::{footer, problem, Step};
use crate::app::interaction::metric::kit;
use crate::app::sidebar::style;
use crate::app::sources::catalog::{explain, Service};
use crate::app::sources::editor::SourceDraft;
use crate::app::sources::finder;
use crate::app::sources::model::{AuthMode, HttpMethod, SourceKey};
use crate::app::PolygramApp;

/// Продолжает подключение, когда пришёл ответ сервиса или Google.
pub(super) fn advance(app: &mut PolygramApp) {
    app.sources.continue_google();
    let done = app
        .sources
        .ui
        .editor
        .as_ref()
        .filter(|draft| draft.tested)
        .map(|draft| draft.config.id.clone());
    let Some(id) = done else { return };
    match app.sources.save_draft() {
        Ok(()) => app.sources.ui.window = Some(Step::Values(id)),
        Err(error) => {
            if let Some(draft) = &mut app.sources.ui.editor {
                draft.tested = false;
                draft.error = Some(error);
            }
        }
    }
}

pub(super) fn render(ui: &mut Ui, app: &mut PolygramApp, next: &mut Option<Step>) {
    let known_google = app.sources.google_client().is_some();
    let Some(draft) = &app.sources.ui.editor else {
        return;
    };
    let service = Service::of(&draft.config);
    let google = draft.config.auth_mode == AuthMode::OAuth2Refresh;
    let busy = draft.test_in_flight || draft.oauth_authorization_in_flight;
    let properties = app
        .sources
        .oauth_status
        .get(&draft.config.id)
        .map(|status| status.properties.clone())
        .unwrap_or_default();
    let (mut go, mut login, mut property) = (false, false, None);
    let ready: Vec<_> = app
        .sources
        .registry()
        .keys()
        .iter()
        .filter(|key| Service::by_code(&key.service).shares_key(service))
        .cloned()
        .collect();
    let Some(draft) = &mut app.sources.ui.editor else {
        return;
    };

    let by_link = service == Service::Other && draft.found.is_none();
    let explanation = match &draft.found {
        Some(found) => format!(
            "Polygram только читает числа. Запрос{} уйдёт на {}.",
            if draft.config.auth_mode == AuthMode::None {
                ""
            } else {
                " с ключом"
            },
            finder::host(&found.url).unwrap_or_default()
        ),
        None => service.explanation().to_owned(),
    };
    ui.label(
        egui::RichText::new(explanation)
            .font(style::regular(14.0))
            .color(MODAL_TEXT),
    );
    ui.add_enabled_ui(!busy, |ui| {
        if service == Service::YouTube {
            kit::heading(ui, "Канал");
            ui.add(controls::field(&mut draft.channel).hint_text("@имя или ссылка на канал"));
        }
        if let Some(found) = &mut draft.found {
            if !found.values.is_empty() {
                kit::heading(ui, "Что можно взять");
                kit::note(
                    ui,
                    found
                        .values
                        .iter()
                        .map(|value| value.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                );
            }
            for ask in &mut found.asks {
                kit::heading(ui, &ask.label);
                ui.add(controls::field(&mut ask.answer).hint_text(ask.hint.as_str()));
            }
        }
        if by_link {
            ui.add(controls::field(&mut draft.config.url).hint_text("https://"));
            kit::heading(ui, "Название");
            ui.add(controls::field(&mut draft.config.name).hint_text("Например, магазин"));
        }
        if google {
            // Google пускает только зарегистрированную программу; второй раз её данные не спрашиваем.
            if !known_google && draft.config.auth_secret_ref.is_empty() {
                kit::heading(ui, "Ключ программы Google (нужен один раз)");
                ui.add(
                    controls::field(&mut draft.config.oauth_client_id)
                        .hint_text("Client ID типа Desktop app"),
                );
                secret(ui, &mut draft.oauth_client_secret_input, "Client secret");
            }
        } else if draft.config.auth_mode != AuthMode::None {
            if !ready.is_empty() {
                kit::heading(ui, "Ключ уже есть. Взять готовый?");
                choose_key(ui, draft, &ready);
            }
            kit::heading(ui, "Ключ");
            let saved = !draft.config.auth_secret_ref.is_empty();
            secret(
                ui,
                &mut draft.config.auth_token,
                if saved {
                    "Ключ сохранён. Новый заменит его везде, где он используется"
                } else {
                    "Ключ"
                },
            );
            kit::note(ui, crate::app::voice::key_store::WHERE_KEPT);
        }
        let found = draft
            .found
            .as_ref()
            .filter(|_| draft.config.auth_mode != AuthMode::None);
        let steps: Vec<&str> = found.map_or_else(
            || service.key_steps().to_vec(),
            |found| found.steps.iter().map(String::as_str).collect(),
        );
        if !steps.is_empty() && draft.config.auth_secret_ref.is_empty() {
            kit::heading(ui, "Как получить ключ");
            for (index, step) in steps.iter().enumerate() {
                kit::note(ui, format!("{}. {step}", index + 1));
            }
        }
        if let Some(page) = found
            .map(|found| found.key_page.as_str())
            .filter(|page| !page.is_empty())
        {
            if controls::link(
                ui,
                format!("Открыть {}", finder::host(page).unwrap_or_default()),
            )
            .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(page));
            }
        }
        if let Some(page) = service.key_page().filter(|_| !google || !known_google) {
            let link = if steps.is_empty() {
                "Где взять ключ?".to_owned()
            } else {
                format!(
                    "Открыть страницу {}",
                    if google { "Google" } else { service.name() }
                )
            };
            if controls::link(ui, link).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(page));
            }
        }
        if draft.config.url.is_empty() && !properties.is_empty() {
            kit::heading(ui, "Какой сайт показывать?");
            kit::row(ui, |ui| {
                for found in &properties {
                    if controls::plain(ui, &found.display_name).clicked() {
                        property = Some(found.property_id.clone());
                    }
                }
            });
        }
        if by_link || service == Service::Analytics {
            crate::app::controls::section("Для разработчика")
                .id_salt("source_developer")
                .show(ui, |ui| developer(ui, draft));
        }
    });
    if let Some(error) = &draft.error {
        problem(ui, &explain(error));
    }
    footer(ui, |ui| {
        if busy {
            let text = if draft.oauth_authorization_in_flight {
                "Жду вход в браузере…"
            } else {
                "Подключаюсь и ищу значения…"
            };
            kit::note(ui, text);
            ui.spinner();
        } else if google {
            login = controls::main(ui, "Войти через Google").clicked();
        } else {
            go = controls::main(ui, "Подключить").clicked();
        }
        if busy && controls::plain(ui, "Отмена").clicked() {
            *next = Some(Step::List);
        }
    });
    let enter = ui.input(|input| input.key_pressed(egui::Key::Enter)) && !busy && !google;
    if go || enter {
        app.sources.connect_draft();
    } else if login {
        app.sources.login_google();
    } else if let Some(property) = property {
        app.sources.choose_property(&property);
    }
}

/// Готовый ключ сервиса или новый. Тысячу ключей показывает список с прокруткой.
fn choose_key(ui: &mut Ui, draft: &mut SourceDraft, ready: &[SourceKey]) {
    let chosen = ready
        .iter()
        .find(|key| key.id == draft.config.auth_secret_ref);
    let before = draft.config.auth_secret_ref.clone();
    let reference = &mut draft.config.auth_secret_ref;
    crate::app::controls::choice("source_ready_key")
        .width(ui.available_width())
        .selected_text(chosen.map_or("Новый ключ", |key| key.name.as_str()))
        .show_ui(ui, |ui| {
            crate::app::controls::option(ui, reference, String::new(), "Новый ключ");
            egui::ScrollArea::vertical().max_height(220.0).show_rows(
                ui,
                20.0,
                ready.len(),
                |ui, range| {
                    for key in &ready[range] {
                        crate::app::controls::option(ui, reference, key.id.clone(), &key.name);
                    }
                },
            );
        });
    if *reference != before {
        draft.config.auth_token.clear();
    }
}

fn secret(ui: &mut Ui, text: &mut String, hint: &str) {
    ui.add(controls::field(text).password(true).hint_text(hint));
}

fn developer(ui: &mut Ui, draft: &mut SourceDraft) {
    let config = &mut draft.config;
    kit::heading(ui, "Метод");
    kit::row(ui, |ui| {
        for (method, name) in [(HttpMethod::Get, "GET"), (HttpMethod::Post, "POST")] {
            if controls::tab(ui, name, config.method == method) {
                config.method = method;
            }
        }
    });
    if config.method == HttpMethod::Post {
        kit::heading(ui, "Тело запроса, JSON");
        ui.add(
            crate::app::controls::area(&mut config.body)
                .font(egui::TextStyle::Monospace)
                .desired_rows(4)
                .desired_width(ui.available_width()),
        );
    }
    kit::heading(ui, "Авторизация");
    kit::row(ui, |ui| {
        for (mode, name) in [
            (AuthMode::None, "Без ключа"),
            (AuthMode::Bearer, "Bearer"),
            (AuthMode::Header, "Заголовок"),
            (AuthMode::Query, "Параметр ссылки"),
            (AuthMode::OAuth2Refresh, "Google OAuth 2.0"),
        ] {
            if controls::tab(ui, name, config.auth_mode == mode) {
                config.auth_mode = mode;
            }
        }
    });
    match config.auth_mode {
        AuthMode::Header => {
            drop(ui.add(controls::field(&mut config.auth_header).hint_text("Название заголовка")))
        }
        AuthMode::Query => {
            drop(ui.add(controls::field(&mut config.auth_query).hint_text("Название параметра")))
        }
        AuthMode::OAuth2Refresh => {
            ui.add(controls::field(&mut config.oauth_client_id).hint_text("Client ID"));
            ui.add(controls::field(&mut config.oauth_scope).hint_text("Scope"));
        }
        AuthMode::None | AuthMode::Bearer => {}
    }
}

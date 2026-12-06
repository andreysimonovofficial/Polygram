//! Окно добавления и изменения источника с фоновой проверкой соединения.

use super::model::{AuthMode, HttpMethod, RefreshMode};
use crate::app::PolygramApp;

/// Отображает редактируемый черновик источника поверх главного окна.
pub fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    if app.sources.ui.editor.is_none() {
        return;
    }
    let is_new = app
        .sources
        .ui
        .editor
        .as_ref()
        .map(|draft| draft.is_new)
        .unwrap_or(false);
    let mut test = false;
    let mut save = false;
    let mut cancel = false;
    egui::Window::new(if is_new {
        "Добавить источник"
    } else {
        "Настройки источника"
    })
    .id(egui::Id::new("source_editor_window"))
    .default_size([560.0, 620.0])
    .resizable(true)
    .collapsible(false)
    .show(ctx, |ui| {
        let draft = app
            .sources
            .ui
            .editor
            .as_mut()
            .expect("editor checked above");
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Название:");
                ui.text_edit_singleline(&mut draft.config.name);
                ui.label("Иконка:");
                egui::ComboBox::from_id_salt("source_icon")
                    .selected_text(&draft.config.icon)
                    .show_ui(ui, |ui| {
                        for icon in ["link", "database", "video", "bank"] {
                            ui.selectable_value(&mut draft.config.icon, icon.to_owned(), icon);
                        }
                    });
            });
            ui.add_space(8.0);
            ui.label("Адрес внешней точки получения данных:");
            ui.add(
                egui::TextEdit::singleline(&mut draft.config.url)
                    .hint_text("https://...")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Способ запроса:");
                egui::ComboBox::from_id_salt("source_http_method")
                    .selected_text(match draft.config.method {
                        HttpMethod::Get => "GET",
                        HttpMethod::Post => "POST",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut draft.config.method, HttpMethod::Get, "GET");
                        ui.selectable_value(&mut draft.config.method, HttpMethod::Post, "POST");
                    });
            });
            if draft.config.method == HttpMethod::Post {
                ui.label("Тело запроса (JSON):");
                ui.add(
                    egui::TextEdit::multiline(&mut draft.config.body)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Авторизация:");
                egui::ComboBox::from_id_salt("source_auth_mode")
                    .selected_text(match draft.config.auth_mode {
                        AuthMode::None => "Не требуется",
                        AuthMode::Bearer => "Bearer token",
                        AuthMode::Header => "Пользовательский заголовок",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut draft.config.auth_mode,
                            AuthMode::None,
                            "Не требуется",
                        );
                        ui.selectable_value(
                            &mut draft.config.auth_mode,
                            AuthMode::Bearer,
                            "Bearer token",
                        );
                        ui.selectable_value(
                            &mut draft.config.auth_mode,
                            AuthMode::Header,
                            "Пользовательский заголовок",
                        );
                    });
            });
            if draft.config.auth_mode != AuthMode::None {
                if draft.config.auth_mode == AuthMode::Header {
                    ui.horizontal(|ui| {
                        ui.label("Название заголовка:");
                        ui.text_edit_singleline(&mut draft.config.auth_header);
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("Токен:");
                    ui.add(
                        egui::TextEdit::singleline(&mut draft.config.auth_token)
                            .password(true)
                            .desired_width(f32::INFINITY),
                    );
                });
            }
            ui.add_space(8.0);
            ui.separator();
            ui.strong("Обновление всех показателей источника");
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("source_refresh_mode")
                    .selected_text(match draft.config.refresh_mode {
                        RefreshMode::Manual => "Вручную и при запуске",
                        RefreshMode::Interval => "Автоматически по периоду",
                        RefreshMode::Event => "По событию (после MVP)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut draft.config.refresh_mode,
                            RefreshMode::Manual,
                            "Вручную и при запуске",
                        );
                        ui.selectable_value(
                            &mut draft.config.refresh_mode,
                            RefreshMode::Interval,
                            "Автоматически по периоду",
                        );
                        ui.add_enabled_ui(false, |ui| {
                            ui.selectable_value(
                                &mut draft.config.refresh_mode,
                                RefreshMode::Event,
                                "По событию (после MVP)",
                            );
                        });
                    });
                if draft.config.refresh_mode == RefreshMode::Interval {
                    ui.label("Период, секунды:");
                    ui.add(
                        egui::DragValue::new(&mut draft.config.refresh_interval_secs)
                            .range(1..=86_400),
                    );
                }
            });
            ui.horizontal(|ui| {
                ui.label("Срок годности:");
                let mut ttl = draft.config.ttl_seconds.unwrap_or(0);
                ui.add_enabled(false, egui::DragValue::new(&mut ttl).suffix(" сек."));
                ui.label("Заглушка до следующего этапа; сейчас значение может быть бессрочным");
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !draft.test_in_flight,
                        egui::Button::new("Проверить соединение"),
                    )
                    .clicked()
                {
                    test = true;
                }
                if draft.test_in_flight {
                    ui.spinner();
                    ui.label("Проверка…");
                }
                ui.label(format!(
                    "Сохранено показателей: {}",
                    draft.config.metrics.len()
                ));
            });
            if let Some(notice) = &draft.notice {
                ui.colored_label(egui::Color32::LIGHT_GREEN, notice);
            }
            if let Some(error) = &draft.error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                let valid =
                    !draft.config.name.trim().is_empty() && !draft.config.url.trim().is_empty();
                if ui
                    .add_enabled(
                        valid && !draft.test_in_flight,
                        egui::Button::new(if is_new {
                            "Подключить"
                        } else {
                            "Сохранить"
                        }),
                    )
                    .clicked()
                {
                    save = true;
                }
                if ui.button("Отмена").clicked() {
                    cancel = true;
                }
            });
        });
    });
    if test {
        app.sources.test_draft();
    }
    if save {
        app.sources.save_draft();
    }
    if cancel {
        app.sources.ui.editor = None;
    }
}

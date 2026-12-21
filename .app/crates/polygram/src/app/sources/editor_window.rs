//! Окно добавления и изменения источника в визуальной системе референса.

use egui::{CornerRadius, Margin, Rect, Stroke, StrokeKind, Vec2};

use super::model::{AuthMode, HttpMethod, RefreshMode, url_contains_secret_query};
use crate::app::{PolygramApp, design};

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
    let editor_id = app
        .sources
        .ui
        .editor
        .as_ref()
        .map(|draft| draft.config.id.clone());
    let oauth_status = editor_id
        .as_deref()
        .and_then(|source_id| app.sources.oauth_authorization_status(source_id))
        .cloned();
    let mut test = false;
    let mut authorize = false;
    let mut save = false;
    let mut cancel = false;
    let window_id = egui::Id::new("source_editor_window");
    let mut window = egui::Window::new("")
        .id(window_id)
        .title_bar(false)
        .drag_area(egui::containers::WindowDrag::Off)
        .frame(design::window_frame(&app.canvas.theme))
        .default_size([540.0, 680.0])
        .min_size([480.0, 480.0])
        .resizable(true)
        .collapsible(false);
    if let Some(position) = app.sources.ui.editor_position {
        window = window.current_pos(position);
    }
    let response = window.show(ctx, |ui| {
        let theme = &app.canvas.theme;
        let mut header_dragged = false;
        egui::Frame::new()
            .fill(theme.window_bg)
            .inner_margin(Margin {
                left: 20,
                top: 18,
                right: 20,
                bottom: 14,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let title = design::window_title(
                        ui,
                        theme,
                        if is_new {
                            "Добавить источник"
                        } else {
                            "Настройки источника"
                        },
                    );
                    let mut drag_rect = title.rect;
                    drag_rect.max.x = drag_rect.min.x + 260.0;
                    header_dragged = design::drag_window(
                        ui,
                        window_id,
                        drag_rect,
                        &mut app.sources.ui.editor_position,
                    )
                    .dragged();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if design::icon_button(ui, theme, egui_lucide::Lucide::X, "Закрыть")
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            });
        egui::Frame::new()
            .inner_margin(Margin {
                left: 20,
                top: 0,
                right: 20,
                bottom: 20,
            })
            .show(ui, |ui| {
                let draft = app
                    .sources
                    .ui
                    .editor
                    .as_mut()
                    .expect("editor checked above");
                egui::ScrollArea::vertical().show(ui, |ui| {
                    design::panel_frame(theme, false).show(ui, |ui| {
                        design::field_label(ui, theme, "Иконка и название");
                        ui.horizontal(|ui| {
                            let rect = Rect::from_center_size(
                                ui.cursor().min + Vec2::splat(17.0),
                                Vec2::splat(34.0),
                            );
                            ui.painter()
                                .rect_filled(rect, CornerRadius::same(4), theme.input_bg);
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(4),
                                Stroke::new(1.0, theme.card_border),
                                StrokeKind::Outside,
                            );
                            design::paint_icon(
                                ui,
                                rect.shrink(8.0),
                                design::source_icon(&draft.config.icon),
                                theme.accent,
                            );
                            ui.advance_cursor_after_rect(rect);
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.config.name)
                                    .hint_text("Например: Внутренняя CRM")
                                    .desired_width(f32::INFINITY),
                            );
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            design::field_label(ui, theme, "Вариант иконки");
                            egui::ComboBox::from_id_salt("source_icon")
                                .selected_text(&draft.config.icon)
                                .show_ui(ui, |ui| {
                                    for icon in ["link", "database", "video", "bank"] {
                                        ui.selectable_value(
                                            &mut draft.config.icon,
                                            icon.to_owned(),
                                            icon,
                                        );
                                    }
                                });
                        });
                        ui.add_space(12.0);

                        design::field_label(ui, theme, "Endpoint URL");
                        let hide_url_secret = url_contains_secret_query(&draft.config.url);
                        design::input_frame(theme, false, false).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("source_http_method")
                                    .selected_text(
                                        egui::RichText::new(match draft.config.method {
                                            HttpMethod::Get => "GET",
                                            HttpMethod::Post => "POST",
                                        })
                                        .family(egui::FontFamily::Monospace)
                                        .size(11.0)
                                        .color(theme.text_muted),
                                    )
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut draft.config.method,
                                            HttpMethod::Get,
                                            "GET",
                                        );
                                        ui.selectable_value(
                                            &mut draft.config.method,
                                            HttpMethod::Post,
                                            "POST",
                                        );
                                    });
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.config.url)
                                        .frame(egui::Frame::NONE)
                                        .password(hide_url_secret)
                                        .font(egui::TextStyle::Monospace)
                                        .hint_text("https://api.example.com/v1/metrics")
                                        .desired_width(f32::INFINITY),
                                );
                            });
                        });
                        if draft.config.method == HttpMethod::Post {
                            ui.add_space(10.0);
                            design::field_label(ui, theme, "Тело запроса (JSON)");
                            ui.add(
                                egui::TextEdit::multiline(&mut draft.config.body)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_rows(4)
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        ui.add_space(12.0);

                        design::field_label(ui, theme, "Авторизация");
                        egui::ComboBox::from_id_salt("source_auth_mode")
                            .selected_text(match draft.config.auth_mode {
                                AuthMode::None => "Без авторизации",
                                AuthMode::Bearer => "Bearer Token",
                                AuthMode::Header => "API Key (Header)",
                                AuthMode::Query => "API Key (query-параметр)",
                                AuthMode::OAuth2Refresh => "Google OAuth 2.0",
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut draft.config.auth_mode,
                                    AuthMode::None,
                                    "Без авторизации",
                                );
                                ui.selectable_value(
                                    &mut draft.config.auth_mode,
                                    AuthMode::Bearer,
                                    "Bearer Token",
                                );
                                ui.selectable_value(
                                    &mut draft.config.auth_mode,
                                    AuthMode::Header,
                                    "API Key (Header)",
                                );
                                ui.selectable_value(
                                    &mut draft.config.auth_mode,
                                    AuthMode::Query,
                                    "API Key (query-параметр)",
                                );
                                ui.selectable_value(
                                    &mut draft.config.auth_mode,
                                    AuthMode::OAuth2Refresh,
                                    "Google OAuth 2.0",
                                );
                            });
                        if draft.config.auth_mode != AuthMode::None {
                            ui.add_space(10.0);
                            if draft.config.auth_mode == AuthMode::OAuth2Refresh {
                                design::field_label(ui, theme, "OAuth client ID (Desktop app)");
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.config.oauth_client_id)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(8.0);
                                design::field_label(ui, theme, "OAuth scope (если нужен)");
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.config.oauth_scope)
                                        .hint_text(
                                            "https://www.googleapis.com/auth/analytics.readonly",
                                        )
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(8.0);
                                design::field_label(ui, theme, "OAuth secret клиента (Desktop app)");
                                let secret_saved = !draft.config.auth_secret_ref.is_empty();
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.oauth_client_secret_input)
                                        .password(true)
                                        .hint_text(if secret_saved {
                                            "•••••••••••· сохранён в хранилище Windows"
                                        } else {
                                            "Вставьте client_secret из Google Cloud Console"
                                        })
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if design::secondary_button(
                                        ui,
                                        theme,
                                        if secret_saved {
                                            "Заменить секрет"
                                        } else {
                                            "Сохранить секрет"
                                        },
                                    )
                                    .clicked()
                                    {
                                        let secret = draft.oauth_client_secret_input.trim();
                                        if secret.is_empty() {
                                            draft.error = Some("Введите client_secret".to_owned());
                                        } else {
                                            let secret_json =
                                                serde_json::json!({ "client_secret": secret })
                                                    .to_string();
                                            let source_id = draft.config.id.clone();
                                            let reference = format!("source:{source_id}");
                                            match crate::app::voice::key_store::save_source_secret(
                                                &reference,
                                                &secret_json,
                                            ) {
                                                Ok(()) => {
                                                    draft.config.auth_secret_ref = reference;
                                                    draft.oauth_client_secret_input.clear();
                                                    draft.error = None;
                                                    draft.notice =
                                                        Some("client_secret сохранён в хранилище Windows.".to_owned());
                                                }
                                                Err(error) => {
                                                    draft.error =
                                                        Some(format!("Не удалось сохранить секрет: {error}"));
                                                }
                                            }
                                        }
                                    }
                                    if secret_saved
                                        && design::secondary_button(ui, theme, "Удалить").clicked()
                                    {
                                        draft.config.auth_secret_ref = String::new();
                                        draft.oauth_client_secret_input.clear();
                                        draft.error = None;
                                        draft.notice = Some("client_secret удалён.".to_owned());
                                    }
                                });
                                ui.add_space(8.0);
                            }
                            if draft.config.auth_mode == AuthMode::Header {
                                design::field_label(ui, theme, "Название заголовка");
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.config.auth_header)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(10.0);
                            }
                            if draft.config.auth_mode == AuthMode::Query {
                                design::field_label(ui, theme, "Имя query-параметра");
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.config.auth_query)
                                        .hint_text("key")
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(10.0);
                            }
                            if draft.config.auth_mode == AuthMode::OAuth2Refresh {
                                design::muted(
                                    ui,
                                    theme,
                                    "Нужен OAuth Client ID типа Desktop app. Если Google потребует client_secret, введите его выше и сохраните; токен сохранится защищённо.",
                                );
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.add_enabled_ui(
                                        !draft.oauth_authorization_in_flight
                                            && !draft.config.oauth_client_id.trim().is_empty(),
                                        |ui| {
                                            if design::secondary_button(
                                                ui,
                                                theme,
                                                if draft.oauth_authorization_in_flight {
                                                    "Ожидаем Google…"
                                                } else {
                                                    "Войти через Google"
                                                },
                                            )
                                            .clicked()
                                            {
                                                authorize = true;
                                            }
                                        },
                                    );
                                    if draft.oauth_authorization_in_flight {
                                        ui.spinner();
                                    } else if !draft.config.auth_secret_ref.is_empty() {
                                        design::muted(ui, theme, "Google-аккаунт подключён");
                                    }
                                });
                                if let Some(status) = &oauth_status {
                                    if status.properties_pending {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            design::muted(
                                                ui,
                                                theme,
                                                "Google подключён; ищем ресурсы GA4…",
                                            );
                                        });
                                    } else if let Some(error) = &status.property_error {
                                        ui.add_space(6.0);
                                        design::muted(
                                            ui,
                                            theme,
                                            format!("Не удалось найти ресурсы GA4: {error}"),
                                        );
                                    } else if !status.properties.is_empty() {
                                        ui.add_space(8.0);
                                        design::field_label(ui, theme, "Ресурс GA4");
                                        let selected_text = draft
                                            .oauth_property_choice
                                            .as_deref()
                                            .and_then(|selected| {
                                                status.properties.iter().find(|property| {
                                                    property.property_id == selected
                                                })
                                            })
                                            .map(|property| {
                                                format!(
                                                    "{} · {}",
                                                    property.display_name, property.property_id
                                                )
                                            })
                                            .unwrap_or_else(|| "Выберите ресурс".to_owned());
                                        egui::ComboBox::from_id_salt("source_ga4_property")
                                            .selected_text(selected_text)
                                            .show_ui(ui, |ui| {
                                                for property in &status.properties {
                                                    let label = format!(
                                                        "{} · {}",
                                                        property.display_name, property.property_id
                                                    );
                                                    if ui
                                                        .selectable_label(
                                                            draft.oauth_property_choice.as_deref()
                                                                == Some(property.property_id.as_str()),
                                                            label,
                                                        )
                                                        .clicked()
                                                    {
                                                        draft.oauth_property_choice =
                                                            Some(property.property_id.clone());
                                                        draft.config.method = HttpMethod::Post;
                                                        draft.config.url = format!(
                                                            "https://analyticsdata.googleapis.com/v1beta/properties/{}:runReport",
                                                            property.property_id
                                                        );
                                                        if draft.config.body.trim().is_empty() {
                                                            draft.config.body = serde_json::json!({
                                                                "dateRanges": [{
                                                                    "startDate": "28daysAgo",
                                                                    "endDate": "today"
                                                                }],
                                                                "metrics": [
                                                                    {"name": "sessions"},
                                                                    {"name": "totalUsers"},
                                                                    {"name": "screenPageViews"}
                                                                ]
                                                            })
                                                            .to_string();
                                                        }
                                                    }
                                                }
                                            });
                                    } else if !status.pending && status.error.is_none() {
                                        ui.add_space(6.0);
                                        design::muted(ui, theme, "Ресурсы GA4 не найдены.");
                                    }
                                }
                            } else {
                                design::field_label(ui, theme, "Токен");
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.config.auth_token)
                                        .password(true)
                                        .hint_text(if draft.config.auth_secret_ref.is_empty() {
                                            "Вставьте токен…"
                                        } else {
                                            "•••••••••••• · сохранён в хранилище Windows"
                                        })
                                        .desired_width(f32::INFINITY),
                                );
                            }
                        }
                    });
                    ui.add_space(12.0);

                    design::panel_frame(theme, false).show(ui, |ui| {
                        design::section_title(ui, theme, "Обновление");
                        ui.add_space(8.0);
                        design::field_label(
                            ui,
                            theme,
                            "Общий режим для всех показателей источника",
                        );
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
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                design::field_label(ui, theme, "Период, секунды");
                                ui.add(
                                    egui::DragValue::new(&mut draft.config.refresh_interval_secs)
                                        .range(1..=86_400),
                                );
                            });
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            design::field_label(ui, theme, "Срок годности");
                            let mut ttl = draft.config.ttl_seconds.unwrap_or(0);
                            ui.add_enabled(false, egui::DragValue::new(&mut ttl).suffix(" сек."));
                        });
                        design::muted(
                            ui,
                            theme,
                            "После MVP · сейчас значение может быть бессрочным",
                        );
                    });

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!draft.test_in_flight, |ui| {
                            if design::secondary_button(ui, theme, "Проверить соединение").clicked()
                            {
                                test = true;
                            }
                        });
                        if draft.test_in_flight {
                            ui.spinner();
                            design::muted(ui, theme, "Проверка…");
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            design::muted(
                                ui,
                                theme,
                                format!("Показателей: {}", draft.config.metrics.len()),
                            );
                        });
                    });
                    if let Some(notice) = &draft.notice {
                        ui.add_space(8.0);
                        ui.colored_label(theme.status_ok, notice);
                    }
                    if let Some(error) = &draft.error {
                        ui.add_space(8.0);
                        ui.colored_label(theme.status_deficit, error);
                    }
                    ui.add_space(16.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let valid = !draft.config.name.trim().is_empty()
                            && !draft.config.url.trim().is_empty()
                            && !draft.test_in_flight;
                        ui.add_enabled_ui(valid, |ui| {
                            if design::primary_button(
                                ui,
                                theme,
                                if is_new {
                                    "Подключить"
                                } else {
                                    "Сохранить"
                                },
                            )
                            .clicked()
                            {
                                save = true;
                            }
                        });
                        if design::secondary_button(ui, theme, "Отмена").clicked() {
                            cancel = true;
                        }
                    });
                });
            });
        header_dragged
    });
    if let Some(response) = response {
        if response.inner != Some(true) {
            let rect = response.response.rect;
            app.sources.ui.editor_position = Some([rect.left(), rect.top()]);
        }
    }
    if test {
        app.sources.test_draft();
    }
    if authorize {
        let source_id = app
            .sources
            .ui
            .editor
            .as_ref()
            .map(|draft| draft.config.id.clone());
        if let Some(source_id) = source_id {
            if let Err(error) = app.sources.start_google_authorization(&source_id) {
                if let Some(draft) = app.sources.ui.editor.as_mut() {
                    draft.error = Some(error);
                }
            }
        }
    }
    if save {
        if let Err(error) = app.sources.save_draft() {
            if let Some(draft) = app.sources.ui.editor.as_mut() {
                draft.error = Some(error);
            }
        }
    }
    if cancel {
        app.sources.ui.editor = None;
    }
}

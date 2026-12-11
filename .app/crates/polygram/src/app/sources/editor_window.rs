//! Окно добавления и изменения источника в визуальной системе референса.

use egui::{CornerRadius, Margin, Rect, Stroke, StrokeKind, Vec2};

use super::model::{AuthMode, HttpMethod, RefreshMode};
use crate::app::{design, PolygramApp};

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
                            });
                        if draft.config.auth_mode != AuthMode::None {
                            ui.add_space(10.0);
                            if draft.config.auth_mode == AuthMode::Header {
                                design::field_label(ui, theme, "Название заголовка");
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.config.auth_header)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(10.0);
                            }
                            design::field_label(ui, theme, "Токен");
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.config.auth_token)
                                    .password(true)
                                    .hint_text("Вставьте токен…")
                                    .desired_width(f32::INFINITY),
                            );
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
    if save {
        app.sources.save_draft();
    }
    if cancel {
        app.sources.ui.editor = None;
    }
}

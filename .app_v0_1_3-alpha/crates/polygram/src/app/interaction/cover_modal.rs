//! Модальное окно «Настроить обложку» для выбора иконки Процесса или Отдела.
//! Источник спецификации:
//! Документация/Продукт/Интерфейс/Сущности/Объекты/Объекты - Оформление/Объекты - Оформление - Обложки.md
//!
//! Декомпозирован по модулям:
//! - `icon_list`   — все уникальные иконки Lucide
//! - `preview_block` — карточка предпросмотра обложки
//! - `icon_grid`   — сетка иконок с поиском

use crate::app::PolygramApp;
use crate::app::log::LogCategory;
use polygram_core::types::NodeKind;
use polygram_canvas::modal;
use egui::{Color32, Stroke, Vec2};
use egui_lucide::Lucide;

pub mod icon_grid;
pub mod icon_list;
pub mod preview_block;

pub use icon_grid::icon_grid;
pub use icon_list::all_lucide_icons;
pub use preview_block::preview_block;

/// Рисование модального окна «Настроить обложку».
/// Вертикальный поток: шапка (modal::header) → тело (предпросмотр + поиск + сетка со скроллом) → подвал (modal::footer).
pub fn render_cover_modal(app: &mut PolygramApp, ctx: &egui::Context) {
    if !app.dialogs.cover_modal_open {
        app.prev_cover_modal_open = false;
        return;
    }

    let object_id = match app.dialogs.cover_modal_object.clone() {
        Some(id) => id,
        None => {
            app.dialogs.reset_cover_modal();
            app.prev_cover_modal_open = false;
            return;
        }
    };

    // Логируем открытие модального окна «Настроить обложку» только один раз при открытии.
    if !app.prev_cover_modal_open {
        app.log_event(
            LogCategory::Ui,
            "modal_open",
            Some(&object_id),
            format!("Открыто модальное окно «Настроить обложку» для объекта {}", object_id),
            None,
            None,
            true,
        );
        app.prev_cover_modal_open = true;
    }

    let object_kind = app
        .canvas
        .objects
        .iter()
        .find(|o| o.id == object_id)
        .map(|o| o.kind)
        .unwrap_or(NodeKind::Process);
    let object_name = app
        .canvas
        .objects
        .iter()
        .find(|o| o.id == object_id)
        .map(|o| o.name.as_str())
        .unwrap_or("Объект");

    let mut close_modal = false;
    let mut save_modal = false;
    let mut reset_icon = false;
    let mut new_icon: Option<Lucide> = None;

    // Центрируем окно по центру экрана (горизонталь + вертикаль).
    let screen_rect = ctx.viewport_rect();
    let win_w = 540.0;
    let win_h = 441.0;
    let win_x = screen_rect.center().x - win_w / 2.0;
    let win_y = screen_rect.center().y - win_h / 2.0;

    // Затемнённый фон позади модального окна (50%).
    modal::paint_overlay(ctx);

    egui::Window::new("Настроить обложку")
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .frame(egui::Frame {
            fill: Color32::TRANSPARENT,
            stroke: Stroke::new(0.0, Color32::TRANSPARENT),
            ..Default::default()
        })
        .fixed_pos([win_x, win_y])
        .fixed_size([win_w, win_h])
        .show(ctx, |ui| {
            modal::modal_frame().show(ui, |ui| {
                // === Шапка (вверху) ===
                if modal::header(
                    ui,
                    "Настроить обложку",
                    "Выберите иконку для обложки объекта",
                    None,
                ) {
                    close_modal = true;
                }

                ui.add_space(10.0);

                // === Тело: карточка предпросмотра + поиск (фиксировано) +
                // сетка иконок (только она прокручивается) ===
                // Тело: ширина 538, отступы 4/20/16/20, зазор между блоками 10.
                // Внутри тела контентная ширина = 538 - 20 - 20 = 498.
                egui::Frame {
                    fill: Color32::TRANSPARENT,
                    stroke: Stroke::new(0.0, Color32::TRANSPARENT),
                    inner_margin: egui::Margin {
                        left: 20,
                        top: 4,
                        right: 20,
                        bottom: 16,
                    },
                    ..Default::default()
                }
                .show(ui, |ui| {
                    // Карточка предпросмотра: ширина 498 (доступная внутри тела).
                    let preview_reset =
                        preview_block(ui, object_name, &app.dialogs.cover_modal_icon, object_kind);
                    if preview_reset {
                        reset_icon = true;
                    }

                    ui.add_space(10.0);

                    // Строка поиска: занимает всю доступную ширину тела.
                    modal::input_field(
                        ui,
                        &mut app.dialogs.cover_modal_search,
                        "Поиск иконки",
                        Vec2::new(ui.available_width(), 32.0),
                        false,
                        egui::Margin {
                            left: 30,
                            top: 7,
                            right: 10,
                            bottom: 7,
                        },
                        true,
                    );

                    ui.add_space(10.0);

                    // Сетка иконок (все уникальные варианты Lucide).
                    // Скроллбар всегда видим.
                    let all_icons = all_lucide_icons();
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                        .show(ui, |ui| {
                            ui.set_width(480.0);
                            if let Some(rect) = icon_grid(
                                ui,
                                &app.dialogs.cover_modal_search,
                                &app.dialogs.cover_modal_icon,
                                &all_icons,
                                &mut new_icon,
                            ) {
                                if !app.dialogs.cover_modal_scrolled {
                                    ui.scroll_to_rect(rect, None);
                                    app.dialogs.cover_modal_scrolled = true;
                                }
                            }
                        });
                });

                // === Подвал (внизу) ===
                if modal::footer(ui) {
                    save_modal = true;
                }
            });
        });

    if reset_icon {
        let default_icon = match object_kind {
            NodeKind::Process => Lucide::FileCheck,
            NodeKind::Department => Lucide::TrendingUp,
            _ => Lucide::FileCheck,
        };
        app.dialogs.cover_modal_icon = default_icon.name().to_owned();
    }
    if let Some(icon) = new_icon {
        app.dialogs.cover_modal_icon = icon.name().to_owned();
    }

    if close_modal {
        app.log_event(
            LogCategory::Ui,
            "modal_close",
            Some(&object_id),
            format!(
                "Модальное окно «Настроить обложку» для объекта {} закрыто без сохранения",
                object_id
            ),
            None,
            None,
            true,
        );
        app.dialogs.reset_cover_modal();
    }
    if save_modal {
        if let Some(id) = app.dialogs.cover_modal_object.clone() {
            app.log_event(
                LogCategory::Ui,
                "modal_choice",
                Some(&id),
                format!(
                    "Выбор в модальном окне «Настроить обложку» для объекта {}: иконка «{}» сохранена",
                    id, app.dialogs.cover_modal_icon
                ),
                None,
                None,
                true,
            );
            app.apply_cmd(polygram_core::Command::SetObjectIcon {
                object: id.clone(),
                icon: app.dialogs.cover_modal_icon.clone(),
            });
        }
        app.dialogs.reset_cover_modal();
    }
}

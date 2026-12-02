//! Модальное окно «Настроить обложку» для выбора иконки Процесса или Отдела.
//! Источник спецификации:
//! Документация/Продукт/Интерфейс/Сущности/Объекты/Объекты - Оформление/Объекты - Оформление - Обложки.md
//!
//! Декомпозирован по модулям:
//! - `icon_list`   — все уникальные иконки Lucide
//! - `preview_block` — карточка предпросмотра обложки
//! - `icon_grid`   — сетка иконок с поиском

use crate::app::PolygramApp;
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
        return;
    }

    let object_id = match app.dialogs.cover_modal_object.clone() {
        Some(id) => id,
        None => {
            app.dialogs.reset_cover_modal();
            return;
        }
    };

    let object_kind = app
        .canvas
        .objects
        .iter()
        .find(|o| o.id == object_id)
        .map(|o| o.kind)
        .unwrap_or(NodeKind::Process);

    let mut close_modal = false;
    let mut save_modal = false;
    let mut reset_icon = false;
    let mut new_icon: Option<Lucide> = None;

    // Центрируем окно по центру экрана (горизонталь + вертикаль).
    let screen_rect = ctx.viewport_rect();
    let win_w = 540.0;
    let win_h = 480.0;
    let win_x = screen_rect.center().x - win_w / 2.0;
    let win_y = screen_rect.center().y - win_h / 2.0;

    egui::Window::new("")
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

                // DEBUG: зазор после шапки (красный)
                {
                    let rect = egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::new(ui.available_width(), 10.0));
                    ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(255, 0, 0));
                    ui.advance_cursor_after_rect(rect);
                }

                // === Тело: карточка предпросмотра + поиск (фиксировано) +
                // сетка иконок (только она прокручивается) ===
                // Тело: ширина 538, отступы 4/20/16/20, зазор между блоками 10.
                // Внутри тела контентная ширина = 538 - 20 - 20 = 498.
                egui::Frame {
                    fill: Color32::from_rgb(0x11, 0x22, 0x33), // DEBUG: цвет фона тела
                    stroke: Stroke::new(1.0, Color32::from_rgb(0xFF, 0x00, 0xFF)), // DEBUG: рамка тела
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
                        preview_block(ui, &app.dialogs.cover_modal_icon, object_kind);
                    if preview_reset {
                        reset_icon = true;
                    }

                    // DEBUG: зазор после превью (зелёный)
                    {
                        let rect = egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::new(ui.available_width(), 10.0));
                        ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(0, 255, 0));
                        ui.advance_cursor_after_rect(rect);
                    }

                    // Строка поиска: ширина 480.
                    modal::input_field(
                        ui,
                        &mut app.dialogs.cover_modal_search,
                        "Поиск иконки",
                        Vec2::new(480.0, 32.0),
                        false,
                        egui::Margin {
                            left: 30,
                            top: 7,
                            right: 10,
                            bottom: 7,
                        },
                        true,
                    );

                    // DEBUG: зазор после поиска (синий)
                    {
                        let rect = egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::new(ui.available_width(), 10.0));
                        ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(0, 0, 255));
                        ui.advance_cursor_after_rect(rect);
                    }

                    // Сетка иконок (все уникальные варианты Lucide).
                    // Скроллбар применяется исключительно к области сетки кнопок с иконками
                    // (высота области 170 px). Карточка предпросмотра и строка поиска при
                    // прокрутке списка не сдвигаются.
                let all_icons = all_lucide_icons();
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .max_height(264.0)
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
            NodeKind::Process => Lucide::BookUp2,
            NodeKind::Department => Lucide::GraphHub,
            _ => Lucide::BookUp2,
        };
        app.dialogs.cover_modal_icon = default_icon.name().to_owned();
    }
    if let Some(icon) = new_icon {
        app.dialogs.cover_modal_icon = icon.name().to_owned();
    }

    if close_modal {
        app.dialogs.reset_cover_modal();
    }
    if save_modal {
        if let Some(id) = &app.dialogs.cover_modal_object {
            app.apply_cmd(polygram_core::Command::SetObjectIcon {
                object: id.clone(),
                icon: app.dialogs.cover_modal_icon.clone(),
            });
        }
        app.dialogs.reset_cover_modal();
    }
}

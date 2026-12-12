//! Взаимодействие с пользователем: контекстное меню, диалоги показателей.

pub mod add_metric;
pub mod container_menu;
pub mod cover_modal;
pub mod create_process;
pub mod metric_menu;
pub mod overlap_notification;
pub mod place_object;
pub mod rename;

use polygram_core::{geometry::ObjectGeom, id_allocator::allocate_id, Rect};

use crate::app::log::LogCategory;

/// Состояние вложенного подменю контекстного меню (только для пустого места холста).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContextSubmenu {
    #[default]
    None,
    Create,
    View,
    Session,
    Settings,
}

/// Контекстное меню по правой кнопке мыши на холсте.
pub fn context_menu(
    app: &mut super::PolygramApp,
    ctx: &egui::Context,
    published: &polygram_core::runtime::Published,
    theme: polygram_canvas::Theme,
    screen_bounds: &crate::app::interaction::overlap_notification::ScreenCellBounds,
) {
    let Some(pos) = app.right_click else {
        return;
    };
    if app.right_click_metric.is_some() {
        metric_menu::render_menu(app, ctx, published);
        return;
    }

    let mut items: Vec<(&str, egui_lucide::Lucide)> = vec![];
    let mut add_metric_request = false;
    let mut add_metric_result = false;
    let mut open_metrics = false;

    if let Some(ref object_id) = app.right_click_object {
        if let Some(obj) = app.canvas.objects.iter().find(|o| o.id == *object_id) {
            if obj.kind == polygram_core::types::NodeKind::Process {
                items.push(("Настроить иконку", egui_lucide::Lucide::Image));
                items.push(("Добавить в Запрос", egui_lucide::Lucide::Plus));
                items.push(("Добавить в Результат", egui_lucide::Lucide::Plus));
                items.push(("Показатели", egui_lucide::Lucide::Settings));
                items.push(("Переименовать", egui_lucide::Lucide::Pencil));
                items.push(("Удалить", egui_lucide::Lucide::Trash));
            } else if obj.kind == polygram_core::types::NodeKind::Department {
                items.push(("Создать Процесс в отделе", egui_lucide::Lucide::SquareEqual));
                items.push(("Создать Подотдел в Отделе", egui_lucide::Lucide::Group));
                items.push(("Настроить иконку", egui_lucide::Lucide::Image));
                items.push(("Переименовать", egui_lucide::Lucide::Pencil));
                items.push(("Удалить", egui_lucide::Lucide::Trash));
            }
        }
    } else {
        items.push(("Создать", egui_lucide::Lucide::SquarePlus));
        items.push(("Поиск", egui_lucide::Lucide::Search));
        items.push(("Вид", egui_lucide::Lucide::Monitor));
        items.push(("Сеанс", egui_lucide::Lucide::Power));
        items.push(("Настройки", egui_lucide::Lucide::Settings));
    }
    let mut close = false;
    let mut create_department = false;
    let mut create_process = false;
    let mut create_process_in_department = false;
    let mut create_department_in_department = false;
    let mut rename = false;
    let mut open_cover_modal = false;
    let mut delete_objects = false;
    let mut open_search = false;
    let mut submenu_create_process = false;
    let mut submenu_create_department = false;
    let mut submenu_settings_log = false;
    let mut submenu_settings_sources = false;
    let mut submenu_settings_voice = false;
    let mut change_fullscreen = None;
    let mut exit_application = false;
    let mut restart_application = false;

    // Логируем открытие контекстного меню один раз (только при первом кадре).
    if app.menu_just_opened {
        if let Some(object_id) = app.right_click_object.clone() {
            app.log_event(
                LogCategory::Ui,
                "context_menu_open",
                Some(&object_id),
                format!("Контекстное меню открыто для объекта {}", object_id),
                None,
                None,
                true,
            );
        } else {
            app.log_event(
                LogCategory::Ui,
                "context_menu_open",
                None,
                "Контекстное меню открыто на пустом месте холста".to_owned(),
                None,
                None,
                true,
            );
        }
    }

    let mut item_rects: Vec<egui::Rect> = Vec::with_capacity(items.len());
    let mut need_clamp = false;
    let mut clamped_pos = pos;
    let mut max_width = 0.0;
    let mut item_height = 0.0;

    let hover_pos = ctx.input(|i| i.pointer.hover_pos());

    egui::Window::new("context_menu_main")
        .title_bar(false)
        .fixed_pos(pos)
        .movable(false)
        .resizable(false)
        .collapsible(false)
        .frame(
            egui::Frame::new()
                .fill(theme.menu_frame_fill)
                .stroke(egui::Stroke::new(
                    theme.menu_frame_stroke_width,
                    theme.menu_frame_stroke_color,
                ))
                .corner_radius(theme.menu_frame_rounding)
                .inner_margin(theme.menu_frame_margin)
                .shadow(theme.shadow),
        )
        .show(ctx, |ui| {
            let style = ui.style();
            let font_id = egui::TextStyle::Button.resolve(style);
            let button_padding = style.spacing.button_padding;
            let item_rounding = theme.menu_item_rounding;
            let item_bg_fill = theme.menu_item_bg_fill;
            let hovered_bg_fill = egui::Color32::from_rgb(52, 52, 52);
            let hover_pos = ctx.input(|i| i.pointer.hover_pos());

            let icon_size = 16.0;
            let icon_gap = 8.0;

            let max_text_width = ui.fonts_mut(|f| {
                items
                    .iter()
                    .map(|(item, _)| {
                        let galley = f.layout_no_wrap(
                            item.to_string(),
                            font_id.clone(),
                            egui::Color32::WHITE,
                        );
                        galley.size().x
                    })
                    .fold(0.0, f32::max)
            });
            let arrow_text_width = ui.fonts_mut(|f| {
                f.layout_no_wrap(">".to_string(), font_id.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            });
            max_width = icon_size
                + icon_gap
                + max_text_width
                + arrow_text_width
                + 2.0 * button_padding.x
                + icon_gap;
            item_height = (font_id.size + 2.0 * button_padding.y) * 1.5;
            let menu_height = item_height * items.len() as f32;

            let screen_rect = ctx.viewport_rect();
            let mut cx = pos.x;
            if cx + max_width > screen_rect.right() {
                cx = screen_rect.right() - max_width;
            }
            if cx < screen_rect.left() {
                cx = screen_rect.left();
            }
            let mut cy = pos.y;
            if cy + menu_height > screen_rect.bottom() {
                cy = screen_rect.bottom() - menu_height;
            }
            if cy < screen_rect.top() {
                cy = screen_rect.top();
            }
            if cx != pos.x || cy != pos.y {
                need_clamp = true;
                clamped_pos = egui::pos2(cx, cy);
            }

            for (item, icon) in &items {
                let cursor = ui.cursor();
                let item_rect =
                    egui::Rect::from_min_size(cursor.min, egui::vec2(max_width, item_height));
                item_rects.push(item_rect);

                let is_hovered = hover_pos.map_or(false, |p| item_rect.contains(p));
                let bg = if is_hovered {
                    hovered_bg_fill
                } else {
                    item_bg_fill
                };
                ui.painter().rect_filled(item_rect, item_rounding, bg);

                let response =
                    ui.interact(item_rect, ui.scope_id().with(item), egui::Sense::click());

                let icon_y_rel = (item_height - icon_size) / 2.0;
                let icon_rect = egui::Rect::from_min_size(
                    item_rect.min + egui::vec2(button_padding.x, icon_y_rel),
                    egui::vec2(icon_size, icon_size),
                );
                icon.color(egui::Color32::WHITE)
                    .size(icon_size)
                    .image()
                    .paint_at(ui, icon_rect);

                let text_color = egui::Color32::WHITE;
                let galley = ui
                    .fonts_mut(|f| f.layout_no_wrap(item.to_string(), font_id.clone(), text_color));
                let text_y_rel = (item_height - galley.size().y) / 2.0;
                let text_pos =
                    item_rect.min + egui::vec2(button_padding.x + icon_size + icon_gap, text_y_rel);
                ui.painter().galley(text_pos, galley, text_color);

                // Стрелка «>» по правому краю для пунктов с вложенным подменю.
                let has_submenu = *item == "Создать"
                    || *item == "Вид"
                    || *item == "Сеанс"
                    || *item == "Настройки";
                if has_submenu {
                    let arrow_galley = ui.fonts_mut(|f| {
                        f.layout_no_wrap(">".to_string(), font_id.clone(), text_color)
                    });
                    let arrow_x = item_rect.max.x - button_padding.x - arrow_galley.size().x;
                    let arrow_y = item_rect.min.y + (item_height - arrow_galley.size().y) / 2.0;
                    ui.painter()
                        .galley(egui::pos2(arrow_x, arrow_y), arrow_galley, text_color);
                }

                if response.clicked() {
                    app.log_event(
                        LogCategory::Ui,
                        "click",
                        Some(item),
                        format!("Нажата кнопка меню «{}»", item),
                        None,
                        None,
                        true,
                    );
                    if *item == "Создать" {
                        app.context_submenu = ContextSubmenu::Create;
                    } else if *item == "Вид" {
                        app.context_submenu = ContextSubmenu::View;
                    } else if *item == "Сеанс" {
                        app.context_submenu = ContextSubmenu::Session;
                    } else if *item == "Настройки" {
                        app.context_submenu = ContextSubmenu::Settings;
                    } else {
                        close = true;
                        if *item == "Создать Отдел" {
                            create_department = true;
                        } else if *item == "Создать Процесс" {
                            create_process = true;
                        } else if *item == "Переименовать" {
                            rename = true;
                        } else if *item == "Создать Процесс в отделе" {
                            create_process_in_department = true;
                        } else if *item == "Создать Подотдел в Отделе" {
                            create_department_in_department = true;
                        } else if *item == "Добавить в Запрос" {
                            add_metric_request = true;
                        } else if *item == "Добавить в Результат" {
                            add_metric_result = true;
                        } else if *item == "Показатели" {
                            open_metrics = true;
                        } else if *item == "Настроить иконку" {
                            open_cover_modal = true;
                        } else if *item == "Удалить" {
                            delete_objects = true;
                        } else if *item == "Поиск" {
                            open_search = true;
                        }
                    }
                }

                if is_hovered && !app.menu_just_opened {
                    if *item == "Создать" {
                        app.context_submenu = ContextSubmenu::Create;
                    } else if *item == "Вид" {
                        app.context_submenu = ContextSubmenu::View;
                    } else if *item == "Сеанс" {
                        app.context_submenu = ContextSubmenu::Session;
                    } else if *item == "Настройки" {
                        app.context_submenu = ContextSubmenu::Settings;
                    }
                }

                ui.allocate_space(item_rect.size());
            }
        });

    // Рендерим вложенное подменю, если открыто.
    let mut hovering_submenu = false;
    const SUBMENU_GAP: f32 = 8.0;
    // Верх подменю align'ится с верхним краем пункта меню, который его вызывает.
    let submenu_trigger_y = match app.context_submenu {
        ContextSubmenu::Create => items.iter().position(|(item, _)| *item == "Создать"),
        ContextSubmenu::View => items.iter().position(|(item, _)| *item == "Вид"),
        ContextSubmenu::Session => items.iter().position(|(item, _)| *item == "Сеанс"),
        ContextSubmenu::Settings => items.iter().position(|(item, _)| *item == "Настройки"),
        ContextSubmenu::None => None,
    }
    .and_then(|idx| item_rects.get(idx))
    .map(|r| r.min.y)
    .unwrap_or(clamped_pos.y);
    // Компенсируем inner_margin окна подменю, чтобы верх первого пункта
    // совпадал с верхним краем пункта меню, который вызывает подменю.
    let submenu_pos = egui::pos2(
        clamped_pos.x + max_width + SUBMENU_GAP,
        submenu_trigger_y - theme.menu_frame_margin.top as f32,
    );

    // Какие пункты верхнего уровня с подменю наведены (с расширенной зоной до подменю).
    let hovering_create_trigger = hover_pos.map_or(false, |p| {
        item_rects
            .iter()
            .zip(items.iter())
            .any(|(rect, (item, _))| {
                if *item != "Создать" {
                    return false;
                }
                let extended =
                    egui::Rect::from_min_max(rect.min, egui::pos2(submenu_pos.x, rect.max.y));
                extended.contains(p)
            })
    });
    let hovering_settings_trigger = hover_pos.map_or(false, |p| {
        item_rects
            .iter()
            .zip(items.iter())
            .any(|(rect, (item, _))| {
                if *item != "Настройки" {
                    return false;
                }
                let extended =
                    egui::Rect::from_min_max(rect.min, egui::pos2(submenu_pos.x, rect.max.y));
                extended.contains(p)
            })
    });
    let hovering_view_trigger = hover_pos.map_or(false, |p| {
        item_rects
            .iter()
            .zip(items.iter())
            .any(|(rect, (item, _))| {
                if *item != "Вид" {
                    return false;
                }
                let extended =
                    egui::Rect::from_min_max(rect.min, egui::pos2(submenu_pos.x, rect.max.y));
                extended.contains(p)
            })
    });
    let hovering_session_trigger = hover_pos.map_or(false, |p| {
        item_rects
            .iter()
            .zip(items.iter())
            .any(|(rect, (item, _))| {
                if *item != "Сеанс" {
                    return false;
                }
                let extended =
                    egui::Rect::from_min_max(rect.min, egui::pos2(submenu_pos.x, rect.max.y));
                extended.contains(p)
            })
    });

    match app.context_submenu {
        ContextSubmenu::Create => {
            let sub_items: Vec<(&str, egui_lucide::Lucide)> = vec![
                ("Процесс", egui_lucide::Lucide::SquareEqual),
                ("Отдел", egui_lucide::Lucide::Group),
            ];

            egui::Window::new("context_submenu_create")
                .title_bar(false)
                .fixed_pos(submenu_pos)
                .movable(false)
                .resizable(false)
                .collapsible(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme.menu_frame_fill)
                        .stroke(egui::Stroke::new(
                            theme.menu_frame_stroke_width,
                            theme.menu_frame_stroke_color,
                        ))
                        .corner_radius(theme.menu_frame_rounding)
                        .inner_margin(theme.menu_frame_margin)
                        .shadow(theme.shadow),
                )
                .show(ctx, |ui| {
                    let style = ui.style();
                    let font_id = egui::TextStyle::Button.resolve(style);
                    let button_padding = style.spacing.button_padding;
                    let item_rounding = theme.menu_item_rounding;
                    let item_bg_fill = theme.menu_item_bg_fill;
                    let hovered_bg_fill = egui::Color32::from_rgb(52, 52, 52);
                    let hover_pos = ctx.input(|i| i.pointer.hover_pos());

                    let icon_size = 16.0;
                    let icon_gap = 8.0;

                    let max_text_width = ui.fonts_mut(|f| {
                        sub_items
                            .iter()
                            .map(|(item, _)| {
                                let galley = f.layout_no_wrap(
                                    item.to_string(),
                                    font_id.clone(),
                                    egui::Color32::WHITE,
                                );
                                galley.size().x
                            })
                            .fold(0.0, f32::max)
                    });
                    let sub_max_width =
                        icon_size + icon_gap + max_text_width + 2.0 * button_padding.x;
                    let sub_item_height = (font_id.size + 2.0 * button_padding.y) * 1.5;
                    let sub_menu_height = sub_item_height * sub_items.len() as f32;

                    let screen_rect = ctx.viewport_rect();
                    let mut cx = submenu_pos.x;
                    if cx + sub_max_width > screen_rect.right() {
                        cx = screen_rect.right() - sub_max_width;
                    }
                    if cx < screen_rect.left() {
                        cx = screen_rect.left();
                    }
                    let mut cy = submenu_pos.y;
                    if cy + sub_menu_height > screen_rect.bottom() {
                        cy = screen_rect.bottom() - sub_menu_height;
                    }
                    if cy < screen_rect.top() {
                        cy = screen_rect.top();
                    }

                    for (item, icon) in &sub_items {
                        let cursor = ui.cursor();
                        let item_rect = egui::Rect::from_min_size(
                            cursor.min,
                            egui::vec2(sub_max_width, sub_item_height),
                        );

                        let is_hovered = hover_pos.map_or(false, |p| item_rect.contains(p));
                        let bg = if is_hovered {
                            hovered_bg_fill
                        } else {
                            item_bg_fill
                        };
                        ui.painter().rect_filled(item_rect, item_rounding, bg);

                        let response =
                            ui.interact(item_rect, ui.scope_id().with(item), egui::Sense::click());

                        let icon_y_rel = (sub_item_height - icon_size) / 2.0;
                        let icon_rect = egui::Rect::from_min_size(
                            item_rect.min + egui::vec2(button_padding.x, icon_y_rel),
                            egui::vec2(icon_size, icon_size),
                        );
                        icon.color(egui::Color32::WHITE)
                            .size(icon_size)
                            .image()
                            .paint_at(ui, icon_rect);

                        let text_color = egui::Color32::WHITE;
                        let galley = ui.fonts_mut(|f| {
                            f.layout_no_wrap(item.to_string(), font_id.clone(), text_color)
                        });
                        let text_y_rel = (sub_item_height - galley.size().y) / 2.0;
                        let text_pos = item_rect.min
                            + egui::vec2(button_padding.x + icon_size + icon_gap, text_y_rel);
                        ui.painter().galley(text_pos, galley, text_color);

                        if response.clicked() {
                            close = true;
                            app.context_submenu = ContextSubmenu::None;
                            if *item == "Процесс" {
                                submenu_create_process = true;
                            } else if *item == "Отдел" {
                                submenu_create_department = true;
                            }
                        }

                        if is_hovered {
                            hovering_submenu = true;
                            app.context_submenu = ContextSubmenu::Create;
                        }

                        ui.allocate_space(item_rect.size());
                    }
                });

            // Не скрываем подменю на пустом месте — только переключаем на другое.
            if hovering_settings_trigger {
                app.context_submenu = ContextSubmenu::Settings;
            } else if hovering_view_trigger {
                app.context_submenu = ContextSubmenu::View;
            } else if hovering_session_trigger {
                app.context_submenu = ContextSubmenu::Session;
            }
        }
        ContextSubmenu::View | ContextSubmenu::Session | ContextSubmenu::Settings => {
            let is_view_submenu = app.context_submenu == ContextSubmenu::View;
            let is_session_submenu = app.context_submenu == ContextSubmenu::Session;
            let (submenu_id, sub_items): (&str, Vec<(&str, egui_lucide::Lucide)>) =
                if is_view_submenu {
                    (
                        "context_submenu_view",
                        vec![
                            ("Полноэкранный", egui_lucide::Lucide::Fullscreen),
                            ("Оконный", egui_lucide::Lucide::AppWindow),
                        ],
                    )
                } else if is_session_submenu {
                    (
                        "context_submenu_session",
                        vec![
                            ("Завершить", egui_lucide::Lucide::LogOut),
                            ("Перезапустить", egui_lucide::Lucide::RotateCcw),
                        ],
                    )
                } else {
                    (
                        "context_submenu_settings",
                        vec![
                            ("Источники", egui_lucide::Lucide::Database),
                            ("Поли", egui_lucide::Lucide::Mic),
                            ("Лог", egui_lucide::Lucide::FileText),
                        ],
                    )
                };

            egui::Window::new(submenu_id)
                .title_bar(false)
                .fixed_pos(submenu_pos)
                .movable(false)
                .resizable(false)
                .collapsible(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme.menu_frame_fill)
                        .stroke(egui::Stroke::new(
                            theme.menu_frame_stroke_width,
                            theme.menu_frame_stroke_color,
                        ))
                        .corner_radius(theme.menu_frame_rounding)
                        .inner_margin(theme.menu_frame_margin)
                        .shadow(theme.shadow),
                )
                .show(ctx, |ui| {
                    let style = ui.style();
                    let font_id = egui::TextStyle::Button.resolve(style);
                    let button_padding = style.spacing.button_padding;
                    let item_rounding = theme.menu_item_rounding;
                    let item_bg_fill = theme.menu_item_bg_fill;
                    let hovered_bg_fill = egui::Color32::from_rgb(52, 52, 52);
                    let hover_pos = ctx.input(|i| i.pointer.hover_pos());

                    let icon_size = 16.0;
                    let icon_gap = 8.0;

                    let max_text_width = ui.fonts_mut(|f| {
                        sub_items
                            .iter()
                            .map(|(item, _)| {
                                let galley = f.layout_no_wrap(
                                    item.to_string(),
                                    font_id.clone(),
                                    egui::Color32::WHITE,
                                );
                                galley.size().x
                            })
                            .fold(0.0, f32::max)
                    });
                    let sub_max_width =
                        icon_size + icon_gap + max_text_width + 2.0 * button_padding.x;
                    let sub_item_height = (font_id.size + 2.0 * button_padding.y) * 1.5;
                    let sub_menu_height = sub_item_height * sub_items.len() as f32;

                    let screen_rect = ctx.viewport_rect();
                    let mut cx = submenu_pos.x;
                    if cx + sub_max_width > screen_rect.right() {
                        cx = screen_rect.right() - sub_max_width;
                    }
                    if cx < screen_rect.left() {
                        cx = screen_rect.left();
                    }
                    let mut cy = submenu_pos.y;
                    if cy + sub_menu_height > screen_rect.bottom() {
                        cy = screen_rect.bottom() - sub_menu_height;
                    }
                    if cy < screen_rect.top() {
                        cy = screen_rect.top();
                    }

                    for (item, icon) in &sub_items {
                        let cursor = ui.cursor();
                        let item_rect = egui::Rect::from_min_size(
                            cursor.min,
                            egui::vec2(sub_max_width, sub_item_height),
                        );

                        let is_hovered = hover_pos.map_or(false, |p| item_rect.contains(p));
                        let bg = if is_hovered {
                            hovered_bg_fill
                        } else {
                            item_bg_fill
                        };
                        ui.painter().rect_filled(item_rect, item_rounding, bg);

                        let response =
                            ui.interact(item_rect, ui.scope_id().with(item), egui::Sense::click());

                        let icon_y_rel = (sub_item_height - icon_size) / 2.0;
                        let icon_rect = egui::Rect::from_min_size(
                            item_rect.min + egui::vec2(button_padding.x, icon_y_rel),
                            egui::vec2(icon_size, icon_size),
                        );
                        icon.color(egui::Color32::WHITE)
                            .size(icon_size)
                            .image()
                            .paint_at(ui, icon_rect);

                        let text_color = egui::Color32::WHITE;
                        let galley = ui.fonts_mut(|f| {
                            f.layout_no_wrap(item.to_string(), font_id.clone(), text_color)
                        });
                        let text_y_rel = (sub_item_height - galley.size().y) / 2.0;
                        let text_pos = item_rect.min
                            + egui::vec2(button_padding.x + icon_size + icon_gap, text_y_rel);
                        ui.painter().galley(text_pos, galley, text_color);

                        if response.clicked() {
                            close = true;
                            app.context_submenu = ContextSubmenu::None;
                            if is_view_submenu {
                                change_fullscreen = Some(*item == "Полноэкранный");
                            } else if is_session_submenu {
                                if *item == "Завершить" {
                                    exit_application = true;
                                } else if *item == "Перезапустить" {
                                    restart_application = true;
                                }
                            } else if *item == "Лог" {
                                submenu_settings_log = true;
                            } else if *item == "Источники" {
                                submenu_settings_sources = true;
                            } else if *item == "Поли" {
                                submenu_settings_voice = true;
                            }
                        }

                        if is_hovered {
                            hovering_submenu = true;
                            app.context_submenu = if is_view_submenu {
                                ContextSubmenu::View
                            } else if is_session_submenu {
                                ContextSubmenu::Session
                            } else {
                                ContextSubmenu::Settings
                            };
                        }

                        ui.allocate_space(item_rect.size());
                    }
                });

            // Не скрываем подменю на пустом месте — только переключаем на другое.
            if hovering_create_trigger {
                app.context_submenu = ContextSubmenu::Create;
            } else if hovering_view_trigger {
                app.context_submenu = ContextSubmenu::View;
            } else if hovering_session_trigger {
                app.context_submenu = ContextSubmenu::Session;
            } else if hovering_settings_trigger {
                app.context_submenu = ContextSubmenu::Settings;
            }
        }
        ContextSubmenu::None => {}
    }

    if let Some(fullscreen) = change_fullscreen {
        app.set_fullscreen(ctx, fullscreen);
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
    }

    if exit_application {
        super::PolygramApp::close_application(ctx);
    }
    if restart_application {
        app.restart_application(ctx);
    }

    // Обработка действий из подменю «Создать».
    if submenu_create_process {
        if let Some(pos) = app.right_click {
            create_process::create_process_at(app, pos, None, published);
        }
        app.right_click = None;
    }

    if submenu_create_department {
        if let Some(pos) = app.right_click {
            let (cx, cy) = app.canvas.screen_to_cell(pos);
            let (cx, cy) = cell_with_one_cell_gap(&app.canvas.objects, cx, cy, 34, 34);
            let existing_ids: Vec<String> =
                app.canvas.objects.iter().map(|o| o.id.clone()).collect();
            let id = allocate_id(&existing_ids);
            let name = format!("Отдел {}", app.engine.hierarchy().object_count() + 1);
            app.apply_cmd(polygram_core::Command::AddObject {
                id: Some(id.clone()),
                name: name.clone(),
                kind: polygram_core::types::NodeKind::Department,
                at: Some([cx, cy]),
                parent: None,
                direction: None,
                author: None,
            });
            app.log_event(
                LogCategory::State,
                "create_object",
                Some(&id),
                format!(
                    "Создан Отдел «{}» в клетке ({},{}), размер 34×34",
                    name, cx, cy
                ),
                None,
                None,
                true,
            );
            crate::app::interaction::overlap_notification::compute_and_set_notifications(
                app,
                &[id.clone()],
                published,
            );
        }
        app.right_click = None;
    }

    if submenu_settings_sources {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.sources.open();
    }

    if submenu_settings_voice {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.open_voice();
    }

    if submenu_settings_log {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.log_panel_open = true;
        app.log_event(
            LogCategory::Ui,
            "log_panel_open",
            None,
            "Боковая панель лога открыта".to_owned(),
            None,
            None,
            true,
        );
    }

    if create_department {
        if let Some(pos) = app.right_click {
            let (cx, cy) = app.canvas.screen_to_cell(pos);
            let (cx, cy) = cell_with_one_cell_gap(&app.canvas.objects, cx, cy, 34, 34);
            let existing_ids: Vec<String> =
                app.canvas.objects.iter().map(|o| o.id.clone()).collect();
            let id = allocate_id(&existing_ids);
            let name = format!("Отдел {}", app.engine.hierarchy().object_count() + 1);
            app.apply_cmd(polygram_core::Command::AddObject {
                id: Some(id.clone()),
                name: name.clone(),
                kind: polygram_core::types::NodeKind::Department,
                at: Some([cx, cy]),
                parent: None,
                direction: None,
                author: None,
            });
            app.log_event(
                LogCategory::State,
                "create_object",
                Some(&id),
                format!(
                    "Создан Отдел «{}» в клетке ({},{}), размер 34×34",
                    name, cx, cy
                ),
                None,
                None,
                true,
            );
            crate::app::interaction::overlap_notification::compute_and_set_notifications(
                app,
                &[id.clone()],
                published,
            );
        }
        app.right_click = None;
    }

    if create_process {
        if let Some(pos) = app.right_click {
            create_process::create_process_at(app, pos, None, published);
        }
        app.right_click = None;
    }

    if create_process_in_department {
        if let Some(pos) = app.right_click {
            create_process::create_process_at(app, pos, app.right_click_object.clone(), published);
        }
        app.right_click = None;
        app.right_click_object = None;
    }

    if create_department_in_department {
        if let Some(pos) = app.right_click {
            let department_id = app.right_click_object.clone();
            if let Some(department_id) = department_id {
                let (cx, cy) = app.canvas.screen_to_cell(pos);
                let existing_ids: Vec<String> =
                    app.canvas.objects.iter().map(|o| o.id.clone()).collect();
                let id = allocate_id(&existing_ids);
                let name = format!("Отдел {}", app.engine.hierarchy().object_count() + 1);

                app.apply_cmd(polygram_core::Command::AddObject {
                    id: Some(id.clone()),
                    name: name.clone(),
                    kind: polygram_core::types::NodeKind::Department,
                    at: Some([cx, cy]),
                    parent: Some(department_id.clone()),
                    direction: None,
                    author: None,
                });
                app.log_event(
                    LogCategory::State,
                    "create_object",
                    Some(&id),
                    format!(
                        "Создан Отдел «{}» в клетке ({},{}), размер 34×34, родитель {}",
                        name, cx, cy, department_id
                    ),
                    None,
                    None,
                    true,
                );
                crate::app::interaction::overlap_notification::compute_and_set_notifications(
                    app,
                    &[id.clone()],
                    published,
                );
            }
        }
        app.right_click = None;
        app.right_click_object = None;
    }

    if rename {
        if let Some(id) = &app.right_click_object {
            let current_name = app
                .canvas
                .objects
                .iter()
                .find(|o| o.id == *id)
                .map(|o| o.name.clone())
                .unwrap_or_default();
            let is_process = app
                .canvas
                .objects
                .iter()
                .any(|o| o.id == *id && o.kind == polygram_core::types::NodeKind::Process);
            if is_process {
                app.dialogs.edit_target = Some(id.clone());
                app.dialogs.edit_input = current_name;
            } else {
                app.rename_target = Some(id.clone());
                app.rename_input = current_name;
            }
        }
        app.right_click = None;
    }

    if add_metric_request {
        if let Some(id) = &app.right_click_object {
            let n = app
                .canvas
                .objects
                .iter()
                .find(|o| o.id == *id)
                .map(|o| o.requests.len())
                .unwrap_or(0);
            app.dialogs.add_metric_defaults(
                id.clone(),
                polygram_core::types::Direction::Request,
                n,
            );
        }
        app.right_click = None;
    }

    if add_metric_result {
        if let Some(id) = &app.right_click_object {
            let n = app
                .canvas
                .objects
                .iter()
                .find(|o| o.id == *id)
                .map(|o| o.results.len())
                .unwrap_or(0);
            app.dialogs
                .add_metric_defaults(id.clone(), polygram_core::types::Direction::Result, n);
        }
        app.right_click = None;
    }

    if open_metrics {
        if let Some(id) = &app.right_click_object {
            app.dialogs.container_menu_target = Some(id.clone());
            container_menu::handle_container_menu_dialog(app, published, theme);
        }
        app.right_click = None;
    }

    if open_cover_modal {
        if let Some(id) = &app.right_click_object {
            let obj = app.canvas.objects.iter().find(|o| o.id == *id);
            if matches!(
                obj.map(|o| o.kind),
                Some(polygram_core::types::NodeKind::Process)
                    | Some(polygram_core::types::NodeKind::Department)
            ) {
                app.dialogs.cover_modal_open = true;
                app.dialogs.cover_modal_object = Some(id.clone());
                app.dialogs.cover_modal_icon = obj.map(|o| o.icon.clone()).unwrap_or_default();
                app.dialogs.cover_modal_scrolled = false;
            }
        }
        app.right_click = None;
    }

    // Обработка диалога добавления показателя (модальное окно).
    // Вызывается один раз за кадр в主 цикле UI (см. app/mod.rs).
    // if app.dialogs.add_metric_target.is_some() {
    //     add_metric::handle_add_metric_dialog(app, ctx, published);
    // }

    // Закрыть меню по клику вне него.
    if !app.menu_just_opened && ctx.input(|i| i.pointer.any_click()) {
        let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
        let clicked_in_menu =
            pointer_pos.map_or(false, |p| item_rects.iter().any(|r| r.contains(p)));
        if !clicked_in_menu {
            close = true;
        }
    }

    // Закрыть меню по нажатию любой клавиши, кроме модификаторов и PrtSc.
    let modifiers = ctx.input(|i| i.modifiers);
    let any_modifier = modifiers.ctrl || modifiers.alt || modifiers.shift || modifiers.command;

    if !app.menu_just_opened
        && !any_modifier
        && ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        })
    {
        close = true;
    }

    if delete_objects {
        if let Some(target) = app.right_click_object.clone() {
            let object_ids = if app.selected_objects.contains(&target) {
                app.selected_objects.clone()
            } else {
                vec![target]
            };
            let _ = crate::app::actions::delete_objects_request(app, object_ids);
        }
        app.right_click = None;
        app.right_click_object = None;
    }

    if open_search {
        app.search.open();
        app.right_click = None;
        app.right_click_object = None;
    }

    if need_clamp {
        app.right_click = Some(clamped_pos);
    }

    if close {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.log_event(
            LogCategory::Ui,
            "context_menu_close",
            None,
            "Контекстное меню закрыто".to_owned(),
            None,
            None,
            true,
        );
    }

    app.menu_just_opened = false;
}

/// Вычислить клетку размещения нового объекта с отступом в одну клетку
/// от существующих объектов.
/// Возвращает исходную клетку клика, если подходящей клетки с отступом не
/// найти — наложение разрешено по умолчанию, уведомление покажется отдельно
/// после создания.
pub(crate) fn cell_with_one_cell_gap(
    objects: &[ObjectGeom],
    cx: i32,
    cy: i32,
    w: i32,
    h: i32,
) -> (i32, i32) {
    let free = |x: i32, y: i32| -> bool {
        let padded = Rect::new(x - 1, y - 1, w + 2, h + 2);
        objects.iter().all(|o| !padded.overlaps(&o.rect))
    };
    if free(cx, cy) {
        return (cx, cy);
    }
    // Spiral-поиск ближайшей клетки с отступом в одну клетку от всех объектов.
    for radius in 1..=200 {
        for dx in -radius..=radius {
            if free(cx + dx, cy - radius) {
                return (cx + dx, cy - radius);
            }
            if free(cx + dx, cy + radius) {
                return (cx + dx, cy + radius);
            }
        }
        for dy in (-radius + 1)..radius {
            if free(cx - radius, cy + dy) {
                return (cx - radius, cy + dy);
            }
            if free(cx + radius, cy + dy) {
                return (cx + radius, cy + dy);
            }
        }
    }
    (cx, cy)
}

/// Диалог переименования отдела (модальное окно).
pub fn rename_dialog(app: &mut super::PolygramApp, ctx: &egui::Context) {
    let rename_target = app.rename_target.clone();
    let mut do_rename = false;

    // Логируем открытие модального окна переименования только один раз при открытии.
    if let Some(target) = &rename_target {
        if !app.prev_rename_target {
            app.log_event(
                LogCategory::Ui,
                "modal_open",
                Some(target),
                format!("Открыто модальное окно переименования отдела «{target}»"),
                None,
                None,
                true,
            );
            app.prev_rename_target = true;
        }
    } else {
        app.prev_rename_target = false;
    }

    if let Some(target) = &rename_target {
        polygram_canvas::modal::paint_overlay(ctx);
        egui::Window::new("")
            .id(egui::Id::new("rename_department_window"))
            .title_bar(false)
            .drag_area(egui::containers::WindowDrag::Off)
            .frame(crate::app::design::window_frame(&app.canvas.theme))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size([400.0, 180.0])
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                let theme = app.canvas.theme;
                egui::Frame::new().inner_margin(egui::Margin::same(20)).show(ui, |ui| {
                    crate::app::design::window_title(ui, &theme, "Переименовать отдел");
                    ui.add_space(6.0);
                    crate::app::design::muted(ui, &theme, format!("Отдел: {target}"));
                    ui.add_space(12.0);
                    ui.add(egui::TextEdit::singleline(&mut app.rename_input).desired_width(f32::INFINITY));
                    ui.add_space(16.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::app::design::primary_button(ui, &theme, "Сохранить").clicked() {
                            do_rename = true;
                            app.log_event(
                                LogCategory::Ui,
                                "modal_choice",
                                Some(target),
                                format!("Выбор в модальном окне переименования отдела «{target}»: Сохранить, новое имя «{}»", app.rename_input),
                                None,
                                None,
                                true,
                            );
                        }
                        if crate::app::design::secondary_button(ui, &theme, "Отмена").clicked() {
                            app.log_event(
                                LogCategory::Ui,
                                "modal_choice",
                                Some(target),
                                format!("Выбор в модальном окне переименования отдела «{target}»: Отмена"),
                                None,
                                None,
                                true,
                            );
                            app.rename_target = None;
                            app.rename_input.clear();
                            app.prev_rename_target = false;
                        }
                    });
                });
            });
    }
    if do_rename && !app.rename_input.is_empty() {
        if let Some(target) = app.rename_target.clone() {
            app.apply_cmd(polygram_core::Command::RenameObject {
                object: target,
                name: app.rename_input.clone(),
            });
        }
        app.rename_target = None;
        app.rename_input.clear();
        app.prev_rename_target = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_core::{layout::Rect, types::NodeKind};

    fn test_object(id: &str, rect: Rect, kind: NodeKind) -> ObjectGeom {
        ObjectGeom {
            ix: 0,
            id: id.to_owned(),
            name: id.to_owned(),
            kind,
            rect,
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: None,
            icon: String::new(),
        }
    }

    /// Отступ в одну клетку сохраняется: при клике рядом с объектом возвращается
    /// клетка, у которой отступ от существующего объекта ровно одна клетка.
    #[test]
    fn cell_with_one_cell_gap_keeps_one_cell_distance() {
        // Существующий объект занимает клетку (10, 10) размером 34×34.
        let objects = vec![test_object(
            "o1",
            Rect::new(10, 10, 34, 34),
            NodeKind::Department,
        )];
        // Клик вплотную справа (клетка 44, 10) — без отступа.
        let (cx, cy) = cell_with_one_cell_gap(&objects, 44, 10, 34, 34);
        // Новый объект должен иметь отступ в одну клетку от существующего.
        let padded = Rect::new(cx - 1, cy - 1, 34 + 2, 34 + 2);
        assert!(
            objects.iter().all(|o| !padded.overlaps(&o.rect)),
            "должен оставаться отступ в одну клетку от существующего объекта"
        );
    }

    /// Свободная клетка используется без сдвига (отступ и так есть).
    #[test]
    fn cell_with_one_cell_gap_uses_free_cell_as_is() {
        let objects: Vec<ObjectGeom> = Vec::new();
        assert_eq!(
            cell_with_one_cell_gap(&objects, 100, 100, 34, 34),
            (100, 100)
        );
    }
}

use super::super::ContextSubmenu;
use super::items::MenuItem;
use super::state::{MainMenuOutput, MenuActions};
use crate::app::log::LogCategory;
use crate::app::PolygramApp;

pub(super) fn render_main_menu(
    app: &mut PolygramApp,
    ctx: &egui::Context,
    pos: egui::Pos2,
    theme: polygram_canvas::Theme,
    items: &[MenuItem],
    actions: &mut MenuActions,
) -> MainMenuOutput {
    let mut item_rects = Vec::with_capacity(items.len());
    let mut need_clamp = false;
    let mut clamped_pos = pos;
    let mut max_width = 0.0;
    let hover_pos = ctx.input(|input| input.pointer.hover_pos());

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
            let button_padding = crate::app::design::MENU_PADDING;
            let item_rounding = theme.menu_item_rounding;
            let item_bg_fill = theme.menu_item_bg_fill;
            let hovered_bg_fill = egui::Color32::from_rgb(52, 52, 52);
            let hover_pos = ctx.input(|input| input.pointer.hover_pos());
            let icon_size = 16.0;
            let icon_gap = 8.0;

            let max_text_width = ui.fonts_mut(|fonts| {
                items
                    .iter()
                    .map(|(item, _)| {
                        let galley = fonts.layout_no_wrap(
                            item.to_string(),
                            font_id.clone(),
                            egui::Color32::WHITE,
                        );
                        galley.size().x
                    })
                    .fold(0.0, f32::max)
            });
            let arrow_text_width = ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(">".to_string(), font_id.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            });
            max_width = icon_size
                + icon_gap
                + max_text_width
                + arrow_text_width
                + 2.0 * button_padding.x
                + icon_gap;
            let item_height = (font_id.size + 2.0 * button_padding.y) * 1.5;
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

            for (item, icon) in items {
                let cursor = ui.cursor();
                let item_rect =
                    egui::Rect::from_min_size(cursor.min, egui::vec2(max_width, item_height));
                item_rects.push(item_rect);
                crate::app::guide::mark(ui, &format!("menu:{item}"), item_rect);

                let is_hovered = hover_pos.map_or(false, |position| item_rect.contains(position));
                let bg = if is_hovered {
                    hovered_bg_fill
                } else {
                    item_bg_fill
                };
                ui.painter().rect_filled(item_rect, item_rounding, bg);

                // Общие пункты отделены от действий с объектом.
                if *item == "Вид" {
                    ui.painter().hline(item_rect.x_range(), item_rect.top(), (1.0, theme.card_border));
                }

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
                let galley = ui.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(item.to_string(), font_id.clone(), text_color)
                });
                let text_y_rel = (item_height - galley.size().y) / 2.0;
                let text_pos =
                    item_rect.min + egui::vec2(button_padding.x + icon_size + icon_gap, text_y_rel);
                ui.painter().galley(text_pos, galley, text_color);

                let has_submenu = *item == "Создать"
                    || *item == "Вид"
                    || *item == "Сеанс";
                if has_submenu {
                    let arrow_galley = ui.fonts_mut(|fonts| {
                        fonts.layout_no_wrap(">".to_string(), font_id.clone(), text_color)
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
                    } else {
                        actions.close = true;
                        if *item == "Создать Отдел" {
                            actions.create_department = true;
                        } else if *item == "Создать Процесс" {
                            actions.create_process = true;
                        } else if *item == "Переименовать" {
                            actions.rename = true;
                        } else if *item == "Создать Процесс в отделе" {
                            actions.create_process_in_department = true;
                        } else if *item == "Создать Подотдел в Отделе" {
                            actions.create_department_in_department = true;
                        } else if *item == "Добавить в Запрос" {
                            actions.add_metric_request = true;
                        } else if *item == "Добавить в Результат" {
                            actions.add_metric_result = true;
                        } else if *item == "Настроить иконку" {
                            actions.open_cover_modal = true;
                        } else if *item == "Удалить" {
                            actions.delete_objects = true;
                        } else if *item == "Изменить" {
                            actions.edit_metric = true;
                        } else if *item == "Настройки" {
                            actions.open_settings = true;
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
                    } else {
                        app.context_submenu = ContextSubmenu::None;
                    }
                }

                ui.allocate_space(item_rect.size());
            }
        });

    MainMenuOutput {
        item_rects,
        need_clamp,
        clamped_pos,
        max_width,
        hover_pos,
    }
}

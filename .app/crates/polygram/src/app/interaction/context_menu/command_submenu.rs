use super::super::ContextSubmenu;
use super::state::MenuActions;
use crate::app::PolygramApp;

const BACKGROUND: &str = "Фоновый режим";

/// В фоне работает только сервер аккаунта, на других компьютерах пункта нет.
fn session_items(server: bool) -> Vec<(&'static str, egui_lucide::Lucide)> {
    let mut items = vec![
        ("Завершить", egui_lucide::Lucide::LogOut),
        ("Перезапустить", egui_lucide::Lucide::RotateCcw),
    ];
    if server {
        items.push((BACKGROUND, egui_lucide::Lucide::Minimize2));
    }
    items
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_command_submenu(
    app: &mut PolygramApp,
    ctx: &egui::Context,
    submenu_pos: egui::Pos2,
    theme: polygram_canvas::Theme,
    actions: &mut MenuActions,
    hovering_create: bool,
    hovering_view: bool,
    hovering_session: bool,
) {
    let is_view_submenu = app.menu.submenu == ContextSubmenu::View;
    let (submenu_id, sub_items): (&str, Vec<(&str, egui_lucide::Lucide)>) = if is_view_submenu {
        (
            "context_submenu_view",
            vec![
                ("Полноэкранный", egui_lucide::Lucide::Fullscreen),
                ("Оконный", egui_lucide::Lucide::AppWindow),
            ],
        )
    } else {
        (
            "context_submenu_session",
            session_items(app.claude.is_server()),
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
            let button_padding = crate::app::design::MENU_PADDING;
            let item_rounding = theme.menu_item_rounding;
            let item_bg_fill = theme.menu_item_bg_fill;
            let hovered_bg_fill = egui::Color32::from_rgb(52, 52, 52);
            let hover_pos = ctx.input(|input| input.pointer.hover_pos());
            let icon_size = 16.0;
            let icon_gap = 8.0;

            let max_text_width = ui.fonts_mut(|fonts| {
                sub_items
                    .iter()
                    .map(|(item, _)| {
                        fonts
                            .layout_no_wrap(item.to_string(), font_id.clone(), egui::Color32::WHITE)
                            .size()
                            .x
                    })
                    .fold(0.0, f32::max)
            });
            let sub_max_width = icon_size + icon_gap + max_text_width + 2.0 * button_padding.x;
            let sub_item_height = (font_id.size + 2.0 * button_padding.y) * 1.5;

            for (item, icon) in &sub_items {
                let cursor = ui.cursor();
                let item_rect = egui::Rect::from_min_size(
                    cursor.min,
                    egui::vec2(sub_max_width, sub_item_height),
                );
                let is_hovered = hover_pos.map_or(false, |position| item_rect.contains(position));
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
                let galley = ui.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(item.to_string(), font_id.clone(), text_color)
                });
                let text_y_rel = (sub_item_height - galley.size().y) / 2.0;
                let text_pos =
                    item_rect.min + egui::vec2(button_padding.x + icon_size + icon_gap, text_y_rel);
                ui.painter().galley(text_pos, galley, text_color);

                if response.clicked() {
                    actions.close = true;
                    app.menu.submenu = ContextSubmenu::None;
                    if is_view_submenu {
                        actions.change_fullscreen = Some(*item == "Полноэкранный");
                    } else if *item == "Завершить" {
                        actions.exit_application = true;
                    } else if *item == "Перезапустить" {
                        actions.restart_application = true;
                    } else if *item == BACKGROUND {
                        app.enter_background();
                    }
                }
                if is_hovered {
                    app.menu.submenu = if is_view_submenu {
                        ContextSubmenu::View
                    } else {
                        ContextSubmenu::Session
                    };
                }
                ui.allocate_space(item_rect.size());
            }
        });

    if hovering_create {
        app.menu.submenu = ContextSubmenu::Create;
    } else if hovering_view {
        app.menu.submenu = ContextSubmenu::View;
    } else if hovering_session {
        app.menu.submenu = ContextSubmenu::Session;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_server_goes_to_the_background() {
        let has = |server| {
            session_items(server)
                .iter()
                .any(|(item, _)| *item == BACKGROUND)
        };
        assert!(has(true) && !has(false));
    }
}

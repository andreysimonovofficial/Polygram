//! Меню показателя под правым кликом.

use crate::app::{actions, design, PolygramApp};

/// Показать пункты «Изменить» и «Удалить» для записи под правым кликом.
pub fn render_menu(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(target) = app.right_click_metric.clone() else {
        return;
    };
    let Some(position) = app.right_click else {
        return;
    };
    let mut close = ctx.input(|input| input.pointer.primary_clicked()) && !app.menu_just_opened;
    let mut edit = false;
    let mut delete = false;
    let theme = app.canvas.theme.clone();
    let items = [
        ("Изменить", egui_lucide::Lucide::Pencil),
        ("Удалить", egui_lucide::Lucide::Trash),
    ];
    let style = ctx.style_of(egui::Theme::Dark);
    let font_id = egui::TextStyle::Button.resolve(&style);
    let button_padding = crate::app::design::MENU_PADDING;
    let max_text_width = ctx.fonts_mut(|fonts| {
        items
            .iter()
            .map(|(text, _)| {
                fonts
                    .layout_no_wrap(text.to_string(), font_id.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            })
            .fold(0.0, f32::max)
    });
    let menu_width = 16.0 + 8.0 + max_text_width + 2.0 * button_padding.x;
    let item_height = (font_id.size + 2.0 * button_padding.y) * 1.5;
    let screen = ctx.viewport_rect();
    let margin = theme.menu_frame_margin;
    let max_x =
        (screen.right() - menu_width - margin.left as f32 - margin.right as f32).max(screen.left());
    let max_y = (screen.bottom()
        - item_height * items.len() as f32
        - margin.top as f32
        - margin.bottom as f32)
        .max(screen.top());
    let clamped_position = egui::pos2(
        position.x.clamp(screen.left(), max_x),
        position.y.clamp(screen.top(), max_y),
    );

    egui::Window::new("metric_context_menu")
        .id(egui::Id::new("metric_context_menu"))
        .title_bar(false)
        .fixed_pos(clamped_position)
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
            for (text, icon) in items {
                if design::context_menu_item(ui, &theme, text, icon, menu_width, item_height)
                    .clicked()
                {
                    match text {
                        "Изменить" => edit = true,
                        "Удалить" => delete = true,
                        _ => {}
                    }
                }
            }
        });
    app.menu_just_opened = false;
    if edit {
        app.open_metric(&target);
        close = true;
    }
    if delete {
        let _ = actions::delete_metric_request(app, &target.object_id, &target.entry_id);
        close = true;
    }
    if close {
        app.right_click = None;
        app.right_click_object = None;
        app.right_click_metric = None;
    }
}

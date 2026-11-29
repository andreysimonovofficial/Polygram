//! Уведомление о наложении объекта.
//! Отображается поверх карточки объекта, когда он пересекается с другим
//! объектом на холсте — как при создании нового объекта (ПКМ на пустом
//! месте), так и при перетаскивании уже существующего объекта за шапку.
//!
//! Содержит текст "Наложение объекта. Переместить объект в ближайшее
//! свободное место?" и единственную кнопку "Да". При нажатии "Да" объект
//! перемещается в ближайшую клетку без пересечения (поиск spiral-ом по
//! клеткам сетки через `Layout::find_free_near`).
//!
//! Уведомление не модальное: за ним нет тёмного фона. Кнопка "Да" белая.

use crate::app::{OverlapNotification, PolygramApp};
use polygram_core::{Command, types::ObjectIx};
use polygram_canvas::paint::object::process_total_height;
use egui::{
    Color32, Context, Pos2, Rect as EguiRect, Stroke, Vec2,
};

/// Размер панели уведомления в пикселях (при zoom = 1.0).
const NOTIFICATION_W: f32 = 340.0;
const NOTIFICATION_H: f32 = 80.0;
const BUTTON_W: f32 = 80.0;
const BUTTON_H: f32 = 28.0;

/// Обработать уведомление о наложении: показать поверх карточки объекта
/// текст и кнопку "Да". При нажатии "Да" переместить объект в ближайшее
/// свободное место.
/// Уведомление не модальное (нет тёмного фона за ним), кнопка "Да" белая.
pub fn handle_overlap_notification(
    app: &mut PolygramApp,
    ctx: &Context,
    published: &polygram_core::runtime::Published,
) {
    let Some(notification) = app.overlap_notification.clone() else {
        return;
    };

    // Найти объект в canvas по ID.
    let Some(obj) = app
        .canvas
        .objects
        .iter()
        .find(|o| o.id == notification.object_id)
    else {
        // Объект удалён — сбрасываем уведомление.
        app.overlap_notification = None;
        return;
    };

    // Вычислить экранный rect карточки объекта.
    let zoom = app.canvas.camera.zoom;
    let screen_pos = app.canvas.cell_to_screen(obj.rect.x, obj.rect.y);
    let card_w = 512.0 * zoom;
    let card_h = process_total_height(obj, &published.dynamic, zoom, card_w);
    let card_rect = EguiRect::from_min_size(screen_pos, Vec2::new(card_w, card_h));

    // Центрируем уведомление по карточке объекта.
    let notify_pos = Pos2::new(
        card_rect.center().x - NOTIFICATION_W / 2.0,
        card_rect.center().y - NOTIFICATION_H / 2.0,
    );

    egui::Window::new("")
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .fixed_pos(notify_pos)
        .fixed_size([NOTIFICATION_W, NOTIFICATION_H])
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgb(0x1E, 0x1E, 0x1E))
                .stroke(Stroke::new(1.0, Color32::from_rgb(0xFF, 0xD7, 0x00)))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("Наложение объекта. Переместить объект в ближайшее свободное место?")
                        .color(Color32::WHITE)
                        .size(14.0),
                );
                ui.add_space(12.0);
                let button = egui::Button::new(
                    egui::RichText::new("Да").color(Color32::from_rgb(0x1E, 0x1E, 0x1E)),
                )
                .fill(Color32::WHITE)
                .min_size(egui::vec2(BUTTON_W, BUTTON_H));
                if ui.add(button).clicked() {
                    move_to_nearest_free(app, &notification);
                }
            });
        });
}

/// Переместить объект в ближайшую свободную клетку.
fn move_to_nearest_free(app: &mut PolygramApp, notification: &OverlapNotification) {
    // Найти объект в canvas, получить его размеры и ObjectIx.
    let Some(obj) = app
        .canvas
        .objects
        .iter()
        .find(|o| o.id == notification.object_id)
    else {
        app.overlap_notification = None;
        return;
    };

    let (w, h) = match obj.kind {
        polygram_core::types::NodeKind::Process => {
            let (w, h) = polygram_core::layout::footprint_for(obj.kind, 0, 0);
            (w as i32, h as i32)
        }
        polygram_core::types::NodeKind::Department => (34, 34),
        _ => {
            let (w, h) = polygram_core::layout::footprint_for(obj.kind, 0, 0);
            (w as i32, h as i32)
        }
    };

    let (cx, cy) = notification.original_cell;

    // Поиск ближайшей свободной клетки spiral-ом от исходной точки.
    // Радиус 200 клеток достаточно для любого реалистичного холста.
    let ignore = Some(ObjectIx(obj.ix));
    if let Some((nx, ny)) = app
        .engine
        .find_free_near(w, h, cx, cy, ignore, 200)
    {
        app.apply_cmd(Command::MoveObject {
            object: notification.object_id.clone(),
            at: [nx, ny],
        });
    }

    app.overlap_notification = None;
}

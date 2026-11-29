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
//!
//! Каждый объект с наложением получает своё уведомление со своим уникальным
//! Widget ID (`format!("overlap_notification_{}", object_id)`), поэтому в
//! одном кадре не может быть двух вызовов `egui::Widget` с одинаковым ID —
//! паника egui устранена.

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

/// Обработать уведомления о наложении: показать по одному на каждый объект,
/// у которого есть жёлтая пунктирная рамка (экранный прямоугольник пересекает
/// другой объект). Источник истины — жёлтая рамка: где рамка, там уведомление.
/// Количество уведомлений равно количеству жёлтых рамок.
///
/// Каждое уведомление рендерится в своём `egui::Window` с уникальным Widget ID
/// на основе ID объекта (`format!("overlap_notification_{}", object_id)`),
/// чтобы в одном кадре не было двух вызовов `egui::Widget` с одинаковым ID
/// (паника egui устранена).
///
/// При нажатии "Да" объект перемещается в ближайшую свободную клетку.
pub fn handle_overlap_notification(
    app: &mut PolygramApp,
    ctx: &Context,
    published: &polygram_core::runtime::Published,
) {
    // Уведомление и жёлтая рамка показываются только после сброса (Drop),
    // никогда во время перетаскивания (Drag). Во время Drag drag_objects не пуст —
    // очищаем уведомления и выходим, чтобы не показывать их рано.
    if !app.drag_objects.is_empty() {
        app.overlap_notifications.clear();
        return;
    }

    // Пересчитать наложения по текущему состоянию холста.
    // Наложения Grupp (острова): процессы связаны цепочкой прямых
    // пересечений карточек процесс-процесс. В каждом острове уведомление
    // только на самом верхнем объекте (с наибольшим индексом — отрисовывается
    // последним, поверх остальных компонента). Отдельные острова на разных
    // частях холста — каждый со своим уведомлением.
    // screen_rect_overlaps_any уже исключает пересечение с прямым
    // родительским отделом, поэтому дочерний процесс отдела не попадает в
    // список наложений.
    let real_overlap_ids: Vec<String> = app
        .canvas
        .objects
        .iter()
        .filter(|o| o.kind == polygram_core::types::NodeKind::Process)
        .filter(|o| app.screen_rect_overlaps_any(&o.id, o))
        .map(|o| o.id.clone())
        .collect();

    let real_indices: Vec<usize> = app
        .canvas
        .objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.kind == polygram_core::types::NodeKind::Process)
        .filter(|(_, o)| real_overlap_ids.iter().any(|id| id == &o.id))
        .map(|(i, _)| i)
        .collect();

    // Парное пересечение процесс-процесс для построения adjacency.
    let screen_rect_of = |obj: &polygram_core::geometry::ObjectGeom| {
        app.object_screen_rect(obj, published)
    };

    let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); app.canvas.objects.len()];
    for &ia in &real_indices {
        let oa = &app.canvas.objects[ia];
        let rect_a = screen_rect_of(oa);
        for &ib in &real_indices {
            if ia == ib {
                continue;
            }
            let ob = &app.canvas.objects[ib];
            let rect_b = screen_rect_of(ob);
            if rect_a.intersects(rect_b) {
                adjacency[ia].push(ib);
            }
        }
    }

    // BFS компоненты, берём верхний (макс. индекс) из каждой.
    let mut visited: Vec<bool> = vec![false; app.canvas.objects.len()];
    let mut overlaps: Vec<String> = Vec::new();
    for &start in &real_indices {
        if visited[start] {
            continue;
        }
        let mut component: Vec<usize> = Vec::new();
        let mut queue: Vec<usize> = vec![start];
        visited[start] = true;
        while let Some(idx) = queue.pop() {
            component.push(idx);
            for &nb in &adjacency[idx] {
                if !visited[nb] {
                    visited[nb] = true;
                    queue.push(nb);
                }
            }
        }
        if let Some(&top) = component.iter().max() {
            overlaps.push(app.canvas.objects[top].id.clone());
        }
    }

    // Сформировать уведомления для всех накладывающихся объектов (без дублей по object_id).
    // Сохраняем original_cell из уже существующего уведомления, если оно было.
    let mut new_notifications: Vec<OverlapNotification> = Vec::with_capacity(overlaps.len());
    for object_id in &overlaps {
        let obj = app
            .canvas
            .objects
            .iter()
            .find(|o| o.id == *object_id)
            .expect("объект из холста");
        let original_cell = app
            .overlap_notifications
            .iter()
            .find(|n| n.object_id == *object_id)
            .map(|n| n.original_cell)
            .unwrap_or((obj.rect.x, obj.rect.y));
        new_notifications.push(OverlapNotification {
            object_id: object_id.clone(),
            original_cell,
        });
    }
    app.overlap_notifications = new_notifications;

    // Отрендерить каждое уведомление со своим уникальным Widget ID.
    let mut clicked_notification: Option<OverlapNotification> = None;
    for notification in &app.overlap_notifications {
        let id = format!("overlap_notification_{}", notification.object_id);

        // Найти объект для геометрии карточки.
        let Some(obj) = app
            .canvas
            .objects
            .iter()
            .find(|o| o.id == notification.object_id)
        else {
            continue;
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

        egui::Window::new(&id)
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
                        clicked_notification = Some(notification.clone());
                    }
                });
            });
    }

    // Применить перемещение для объекта, по которому нажали "Да".
    if let Some(notification) = clicked_notification {
        move_to_nearest_free(app, &notification);
    }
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

    // Убрать уведомление для перемещённого объекта (остальные остаются).
    app.overlap_notifications
        .retain(|n| n.object_id != notification.object_id);
}

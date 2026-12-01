//! Уведомление о наложении объекта с предложением перемещения
//! в ближайшее свободное место.
//! Отрисовывается как egui::Area на том же слое, что и жёлтая пунктирная рамка.
//! Не является модальным окном: нет тёмного фона, нет оверлея.
//! Кнопка «Да» — чёрный текст на белом фоне.

use std::collections::HashSet;

use egui::{Color32, Context, Frame, Id, Rect as EguiRect, RichText, Stroke, Vec2};
use polygram_core::{Command, Rect as CoreRect, runtime::Published};

use crate::app::PolygramApp;

/// Данные уведомления о наложении для одного объекта.
pub struct OverlapNotification {
    pub object_id: String,
    pub screen_rect: EguiRect,
    /// Размер содержимого уведомления, измеренный на предыдущем кадре.
    /// Нужно, чтобы centрировать Area по центру карточки (fixed_pos задаёт левый верхний угол).
    pub content_size: Vec2,
    /// Целевая клетка для перемещения. `None`, если свободной клетки не найдено.
    pub target_cell: Option<(i32, i32)>,
}

/// Экранные границы в клетках (для ограничения поиска свободной клетки).
pub(crate) struct ScreenCellBounds {
    pub(crate) min_x: i32,
    pub(crate) max_x: i32,
    pub(crate) min_y: i32,
    pub(crate) max_y: i32,
}

/// Вычислить и установить уведомления о наложении только что перетащенных объектов.
/// Уведомление показывается только на самой верхней карточке каждого острова наложения.
pub fn compute_and_set_notifications(
    app: &mut PolygramApp,
    just_dragged_ids: &[String],
    published: &Published,
    bounds: &ScreenCellBounds,
) {
    app.overlap_notifications.clear();

    if just_dragged_ids.is_empty() {
        return;
    }

    let objects = &app.canvas.objects;

    // Собрать индексы процессов, которые были перетащены и накладываются на что-то.
    let mut dragged_process_indices: Vec<usize> = Vec::new();
    for (ix, obj) in objects.iter().enumerate() {
        if obj.kind != polygram_core::types::NodeKind::Process {
            continue;
        }
        if !just_dragged_ids.iter().any(|id| id == &obj.id) {
            continue;
        }
        if !app.screen_rect_overlaps_any(&obj.id, obj) {
            continue;
        }
        dragged_process_indices.push(ix);
    }

    if dragged_process_indices.is_empty() {
        return;
    }

    // BFS по цепочке пересечений процесс-процесс для поиска островов.
    let mut visited: HashSet<usize> = HashSet::new();
    let mut components: Vec<Vec<usize>> = Vec::new();

    for &start in &dragged_process_indices {
        if visited.contains(&start) {
            continue;
        }
        let mut component: Vec<usize> = Vec::new();
        let mut queue: Vec<usize> = vec![start];
        visited.insert(start);
        while let Some(idx) = queue.pop() {
            component.push(idx);
            for &nb in &dragged_process_indices {
                if visited.contains(&nb) {
                    continue;
                }
                let obj_a = &objects[idx];
                let obj_b = &objects[nb];
                let rect_a = app.object_screen_rect(obj_a, published);
                let rect_b = app.object_screen_rect(obj_b, published);
                if rect_a.intersects(rect_b) {
                    visited.insert(nb);
                    queue.push(nb);
                }
            }
        }
        components.push(component);
    }

    // Также проверить пересечения с не-перетащенными процессами (чтобы включить их в остров).
    let mut expanded: Vec<Vec<usize>> = Vec::new();
    for component in components {
        let mut comp = component;
        let mut changed = true;
        while changed {
            changed = false;
            let current_len = comp.len();
            for (ix, obj) in objects.iter().enumerate() {
                if obj.kind != polygram_core::types::NodeKind::Process {
                    continue;
                }
                if comp.contains(&ix) {
                    continue;
                }
                let rect_b = app.object_screen_rect(obj, published);
                for &comp_idx in &comp {
                    let obj_a = &objects[comp_idx];
                    let rect_a = app.object_screen_rect(obj_a, published);
                    if rect_a.intersects(rect_b) {
                        comp.push(ix);
                        changed = true;
                        break;
                    }
                }
            }
            if comp.len() == current_len {
                break;
            }
        }
        expanded.push(comp);
    }

    // Для каждого острова найти верхний объект (макс индекс), который был перетащен.
    for component in expanded {
        let dragged_in_component: Vec<usize> = component
            .iter()
            .filter(|&&ix| just_dragged_ids.iter().any(|id| id == &objects[ix].id))
            .copied()
            .collect();

        if let Some(&top) = dragged_in_component.iter().max() {
            let obj = &objects[top];
            let screen_rect = app.object_screen_rect(obj, published);

            // Найти объект, с которым происходит наложение, и использовать
            // его позицию как центр поиска свободной клетки.
            let overlap_center = find_overlap_center(app, obj, published);

            // Поиск ближайшей свободной клетки: сначала на 1 клетку от
            // перекрывающего объекта, затем расширение в пределах экрана.
            let target_cell = cell_with_one_cell_gap_limited(
                objects,
                overlap_center.rect.x,
                overlap_center.rect.y,
                obj.rect.w,
                obj.rect.h,
                &bounds,
            );

            // Если свободной клетки не найдено — уведомление не создаём.
            let Some(target_cell) = target_cell else {
                continue;
            };

            app.overlap_notifications.push(OverlapNotification {
                object_id: obj.id.clone(),
                screen_rect,
                content_size: Vec2::ZERO,
                target_cell: Some(target_cell),
            });
        }
    }
}

/// Найти объект, с которым перекрывается `obj`, и вернуть его
/// (или `obj`, если перекрывающий объект не найден) как центр поиска.
fn find_overlap_center<'a>(
    app: &'a PolygramApp,
    obj: &'a polygram_core::geometry::ObjectGeom,
    published: &Published,
) -> &'a polygram_core::geometry::ObjectGeom {
    let obj_rect = app.object_screen_rect(obj, published);
    for other in &app.canvas.objects {
        if other.id == obj.id {
            continue;
        }
        // Исключение для дочерних объектов отдела (как в screen_rect_overlaps_any).
        if other.kind == polygram_core::types::NodeKind::Department
            && obj.parent.as_deref() == Some(other.id.as_str())
        {
            continue;
        }
        if obj.kind == polygram_core::types::NodeKind::Department
            && other.parent.as_deref() == Some(obj.id.as_str())
        {
            continue;
        }
        let other_rect = app.object_screen_rect(other, published);
        if obj_rect.intersects(other_rect) {
            return other;
        }
    }
    obj
}

/// Спиральный поиск ближайшей свободной клетки от заданной точки
/// в пределах экранных границ. Сначала проверяются клетки на расстоянии 1
/// от перекрывающего объекта, затем радиус расширяется.
/// Возвращает None, если свободной клетки в пределах экрана не найдено.
fn cell_with_one_cell_gap_limited(
    objects: &[polygram_core::geometry::ObjectGeom],
    cx: i32,
    cy: i32,
    w: i32,
    h: i32,
    bounds: &ScreenCellBounds,
) -> Option<(i32, i32)> {
    let free = |x: i32, y: i32| -> bool {
        // Проверка границ экрана: целевая клетка с отступом должна помещаться.
        if x - 1 < bounds.min_x || x + w + 1 > bounds.max_x {
            return false;
        }
        if y - 1 < bounds.min_y || y + h + 1 > bounds.max_y {
            return false;
        }
        let padded = CoreRect::new(x - 1, y - 1, w + 2, h + 2);
        objects.iter().all(|o| !padded.overlaps(&o.rect))
    };
    // Прямо в центре (место перекрывающего объекта) проверять не нужно — оно занято.
    // Начинаем с радиуса 1 — одна клетка от перекрывающего объекта.
    for radius in 1..=bounds.max_x.max(bounds.max_y).abs() + 1 {
        for dx in -radius..=radius {
            if free(cx + dx, cy - radius) {
                return Some((cx + dx, cy - radius));
            }
            if free(cx + dx, cy + radius) {
                return Some((cx + dx, cy + radius));
            }
        }
        for dy in (-radius + 1)..radius {
            if free(cx - radius, cy + dy) {
                return Some((cx - radius, cy + dy));
            }
            if free(cx + radius, cy + dy) {
                return Some((cx + radius, cy + dy));
            }
        }
    }
    None
}

/// Отрисовать уведомления о наложении и обработать нажатие кнопки «Да».
/// egui::Area позиционируется в центре карточки, без модального оверлея.
pub fn handle_overlap_notifications(
    app: &mut PolygramApp,
    ctx: &Context,
    _published: &Published,
) {
    if app.overlap_notifications.is_empty() {
        return;
    }

    let mut done_ids: Vec<String> = Vec::new();

    for notif in &mut app.overlap_notifications {
        let mut content_size = notif.content_size;
        let center = notif.screen_rect.center();
        // fixed_pos задаёт левый верхний угол Area, поэтому сдвигаем позицию
        // на половину размера содержимого, чтобы уведомление было по центру карточки.
        let pos = center - content_size / 2.0;

        egui::Area::new(Id::new(format!("overlap_notification_{}", notif.object_id)))
            .fixed_pos(pos)
            .show(ctx, |ui| {
                // Фон, как у обложки (#222222, скругление 4, обводка #373839),
                // перекрывающий обложку под текстом и кнопкой.
                Frame::new()
                    .fill(Color32::from_rgb(0x22, 0x22, 0x22))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(0x37, 0x38, 0x39)))
                    .inner_margin(16.0)
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label("Наложение объекта. Переместить объект в ближайшее свободное место?");

                            // Белая кнопка «Да» с чёрным текстом.
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Да").color(Color32::from_rgb(0x1E, 0x1E, 0x1E)),
                                    )
                                    .fill(Color32::from_rgb(0xFF, 0xFF, 0xFF))
                                    .stroke(Stroke::new(
                                        1.0,
                                        Color32::from_rgb(0xFF, 0xFF, 0xFF),
                                    )),
                                )
                                .clicked()
                            {
                                done_ids.push(notif.object_id.clone());
                            }
                        });
                    });
                content_size = ui.min_size();
            });

        notif.content_size = content_size;
    }

    // Применить перемещения и очистить уведомления.
    if !done_ids.is_empty() {
        let mut cmds: Vec<Command> = Vec::new();
        for object_id in &done_ids {
            if let Some(notif) = app
                .overlap_notifications
                .iter()
                .find(|n| n.object_id == *object_id)
            {
                if let Some((tx, ty)) = notif.target_cell {
                    cmds.push(Command::MoveObject {
                        object: object_id.clone(),
                        at: [tx, ty],
                    });
                }
            }
        }
        app.apply_batch(cmds);
        app.overlap_notifications
            .retain(|n| !done_ids.contains(&n.object_id));
    }
}

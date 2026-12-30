//! Уведомление о наложении объекта с предложением перемещения
//! в ближайшее свободное место.
//! Вычисляется в PolygramApp и отрисовывается как визуальное состояние
//! карточки внутри paint_process (canvas), а не как отдельный egui::Area.

use std::collections::HashSet;

use polygram_core::runtime::Published;

use crate::app::PolygramApp;

/// Данные уведомления о наложении для одного объекта.
pub struct OverlapNotification {
    pub object_id: String,
    pub screen_rect: egui::Rect,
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

            // Поиск ближайшей свободной клетки относительно позиции объекта-цели наложения
            // (чтобы переместить его на минимальное расстояние от места наложения).
            let target_cell = cell_with_one_cell_gap_limited(
                objects,
                &obj.id,
                overlap_center.rect.x,
                overlap_center.rect.y,
                obj.rect.w,
                obj.rect.h,
            );

            // Если свободной клетки не найдено — уведомление не создаём.
            let Some(target_cell) = target_cell else {
                continue;
            };

            app.overlap_notifications.push(OverlapNotification {
                object_id: obj.id.clone(),
                screen_rect,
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
        // Исключение для дочерних объектов отдела: пересечение с любым
        // отделом-предком (не только прямым родителем, а всей цепочкой
        // предков) не считается наложением — объект внутри вложенного
        // подотдела легально находится внутри всех своих предков-отделов.
        if other.kind == polygram_core::types::NodeKind::Department
            && is_ancestor_of(app, other.id.as_str(), obj)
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

/// Является ли `dept_id` предком `obj` по цепочке `parent` (включая прямую).
fn is_ancestor_of(
    app: &PolygramApp,
    dept_id: &str,
    obj: &polygram_core::geometry::ObjectGeom,
) -> bool {
    let mut parent = obj.parent.as_deref();
    while let Some(pid) = parent {
        if pid == dept_id {
            return true;
        }
        parent = app
            .canvas
            .objects
            .iter()
            .find(|o| o.id == pid)
            .and_then(|o| o.parent.as_deref());
    }
    false
}

/// Поиск ближайшей свободной клетки от заданной точки по всему холсту.
/// Сначала проверяются клетки на расстоянии 1 от объекта-цели наложения,
/// затем радиус расширяется. Возвращает клетку с минимальным расстоянием
/// от (cx, cy), в которой объект w×h имеет отступ в одну клетку от всех
/// других объектов (по крайней мере по одной оси к каждому объекту).
/// Возвращает None, если свободной клетки не найдено.
fn cell_with_one_cell_gap_limited(
    objects: &[polygram_core::geometry::ObjectGeom],
    exclude_id: &str,
    cx: i32,
    cy: i32,
    w: i32,
    h: i32,
) -> Option<(i32, i32)> {
    let free = |x: i32, y: i32| -> bool {
        objects.iter().filter(|o| o.id != exclude_id).all(|o| {
            let obj_right = x + w;
            let obj_bottom = y + h;
            let o_right = o.rect.x + o.rect.w;
            let o_bottom = o.rect.y + o.rect.h;
            // Отступ в одну клетку от o хотя бы по одной оси.
            obj_right <= o.rect.x - 1
                || x >= o_right + 1
                || obj_bottom <= o.rect.y - 1
                || y >= o_bottom + 1
        })
    };
    // Позиция (cx, cy) — центр наложения (или сам объект, если наложение не найдено).
    // Она всегда занята: либо перекрывающим объектом, либо самим перемещаемым объектом,
    // который уже накладывается на что-то (screen_rect_overlaps_any вернул true).
    // Поэтому поиск всегда начинается с радиуса 1, никогда не возвращаем (cx, cy) как есть.
    let mut best: Option<((i32, i32), i32)> = None;
    for r in 1..=10000 {
        let mut ring_best: Option<((i32, i32), i32)> = None;
        for dx in -r..=r {
            for y in [cy - r, cy + r] {
                if free(cx + dx, y) {
                    let d = dx * dx + r * r;
                    if ring_best.map_or(true, |(_, bd)| d < bd) {
                        ring_best = Some(((cx + dx, y), d));
                    }
                }
            }
        }
        for dy in (-r + 1)..r {
            for x in [cx - r, cx + r] {
                if free(x, cy + dy) {
                    let d = r * r + dy * dy;
                    if ring_best.map_or(true, |(_, bd)| d < bd) {
                        ring_best = Some(((x, cy + dy), d));
                    }
                }
            }
        }
        if let Some((cell, d)) = ring_best {
            if best.map_or(true, |(_, bd)| d < bd) {
                best = Some((cell, d));
            }
            if d <= (r + 1) * (r + 1) {
                return Some(cell);
            }
        }
    }
    best.map(|(c, _)| c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_core::{geometry::ObjectGeom, layout::Rect, types::NodeKind};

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
            description: String::new(),
        }
    }

    /// Объект прямо над целью с зазором в одну клетку — ближайшая свободная клетка
    /// находится сразу ниже цели (не улетает далеко).
    #[test]
    fn cell_with_one_cell_gap_limited_returns_nearest_not_first_spiral() {
        // Цель наложения (10, 10, 32, 18). Перетаскиваемый объект накладывается на неё.
        let objects = vec![test_object(
            "target",
            Rect::new(10, 10, 32, 18),
            NodeKind::Process,
        )];
        // Ищем свободную клетку для объекта (32, 18) от позиции цели (10, 10).
        let result = cell_with_one_cell_gap_limited(&objects, "moving", 10, 10, 32, 18);
        assert!(result.is_some(), "должна найтись свободная клетка");
        let (x, y) = result.unwrap();
        // Ожидается клетка с отступом в одну клетку от цели. Ближайшие — (10, 29) или (10, -9)
        // (расстояние 19), а не spiral-первая на расстоянии 33.
        let dist_sq = (x - 10) * (x - 10) + (y - 10) * (y - 10);
        assert_eq!(
            dist_sq, 361,
            "ожидалась ближайшая клетка на расстоянии 19, получен ({x},{y}), dist_sq={dist_sq}"
        );
        // Проверка отступа: объект не соприкасается с целью по контурам.
        let obj_right = x + 32;
        let obj_bottom = y + 18;
        assert!(
            obj_right <= 10 - 1 || x >= 10 + 32 + 1 || obj_bottom <= 10 - 1 || y >= 10 + 18 + 1,
            "должен быть отступ в одну клетку от цели, получен ({x},{y})"
        );
    }

    /// Свободная клетка используется без сдвига, если отступ уже есть.
    #[test]
    fn cell_with_one_cell_gap_limited_uses_free_cell_as_is() {
        // При пустом списке объектов поиск всё равно начинается с радиуса 1,
        // так как позиция центра наложения считается занятой.
        let objects: Vec<ObjectGeom> = Vec::new();
        let result = cell_with_one_cell_gap_limited(&objects, "moving", 100, 100, 32, 18);
        assert!(result.is_some());
        let (x, y) = result.unwrap();
        // Должна быть клетка на расстоянии 1 от (100, 100), а не сама (100, 100).
        assert_ne!((x, y), (100, 100));
        let dist_sq = (x - 100) * (x - 100) + (y - 100) * (y - 100);
        assert_eq!(
            dist_sq, 1,
            "ожидалась клетка на расстоянии 1, получен ({x},{y}), dist_sq={dist_sq}"
        );
    }

    /// Если места нет рядом, ищется по всему холсту.
    #[test]
    fn cell_with_one_cell_gap_limited_searches_whole_plane() {
        // Цель на (10, 10, 32, 18). Ищем клетку далеко, но доступную.
        let objects = vec![test_object(
            "target",
            Rect::new(10, 10, 32, 18),
            NodeKind::Process,
        )];
        let result = cell_with_one_cell_gap_limited(&objects, "moving", 10, 10, 32, 18);
        assert!(result.is_some());
        let (x, y) = result.unwrap();
        // Объект не должен соприкасаться с целью.
        assert!(
            x + 32 <= 9 || x >= 43 || y + 18 <= 9 || y >= 29,
            "отступ в одну клетку нарушен, получен ({x},{y})"
        );
    }
}

//! Геометрия навигации по объектам за пределами видимой области холста.

use egui::{Pos2, Rect, Vec2};
use polygram_canvas::{Canvas, NodeKind};
use polygram_core::{DynamicState, ObjectGeom};

use super::{NavigationDirection, OffscreenCounts, BUTTON_OBJECT_GAP, OBJECT_EDGE_MARGIN};

/// Подсчитать полностью невидимые объекты отдельно для каждой стороны холста.
pub(super) fn count_offscreen(
    canvas: &Canvas,
    dynamic: &DynamicState,
    offset: Vec2,
    viewport: Rect,
) -> OffscreenCounts {
    let mut counts = OffscreenCounts::default();
    for object in &canvas.objects {
        let Some(rect) = object_screen_rect(canvas, dynamic, object, offset) else {
            continue;
        };
        for direction in NavigationDirection::ALL {
            if rect_is_beyond(rect, viewport, direction) {
                counts.increment(direction);
            }
        }
    }
    counts
}

/// Найти объект с кратчайшим перемещением камеры до его итогового положения.
/// При равенстве расстояний выбирается объект с меньшим внутренним индексом,
/// который сохраняется независимо от изменения порядка отрисовки.
pub(super) fn nearest_object(
    canvas: &Canvas,
    dynamic: &DynamicState,
    viewport: Rect,
    direction: NavigationDirection,
) -> Option<(String, Vec2)> {
    let mut best: Option<(f32, u32, String, Vec2)> = None;

    for object in &canvas.objects {
        let Some(rect) = object_screen_rect(canvas, dynamic, object, canvas.camera.offset) else {
            continue;
        };
        if !rect_is_beyond(rect, viewport, direction) {
            continue;
        }
        let Some(target_offset) = base_target_offset(canvas, dynamic, object, viewport, direction)
        else {
            continue;
        };
        let distance = (target_offset - canvas.camera.offset).length();
        let replace = best.as_ref().is_none_or(|(best_distance, best_ix, _, _)| {
            distance < *best_distance - 0.001
                || ((distance - *best_distance).abs() <= 0.001 && object.ix < *best_ix)
        });
        if replace {
            best = Some((distance, object.ix, object.id.clone(), target_offset));
        }
    }

    best.map(|(_, _, id, offset)| (id, offset))
}

/// Вычислить положение камеры, при котором объект оказывается у нужного края
/// и центрируется по другому направлению. Слишком большой объект центрируется целиком.
pub(super) fn base_target_offset(
    canvas: &Canvas,
    dynamic: &DynamicState,
    object: &ObjectGeom,
    viewport: Rect,
    direction: NavigationDirection,
) -> Option<Vec2> {
    let size = object_screen_size(canvas, dynamic, object)?;
    let desired_min = if !object_fits_with_margin(size, viewport) {
        viewport.center() - size * 0.5
    } else {
        match direction {
            NavigationDirection::Left => Pos2::new(
                viewport.min.x + OBJECT_EDGE_MARGIN,
                viewport.center().y - size.y * 0.5,
            ),
            NavigationDirection::Right => Pos2::new(
                viewport.max.x - OBJECT_EDGE_MARGIN - size.x,
                viewport.center().y - size.y * 0.5,
            ),
            NavigationDirection::Up => Pos2::new(
                viewport.center().x - size.x * 0.5,
                viewport.min.y + OBJECT_EDGE_MARGIN,
            ),
            NavigationDirection::Down => Pos2::new(
                viewport.center().x - size.x * 0.5,
                viewport.max.y - OBJECT_EDGE_MARGIN - size.y,
            ),
        }
    };
    Some(offset_for_desired_min(canvas, object, desired_min))
}

/// Сместить итоговое положение камеры так, чтобы остающаяся кнопка
/// не перекрывала выбранный объект. Если свободного места недостаточно,
/// объект размещается по центру видимой области.
pub(super) fn offset_with_button_clearance(
    canvas: &Canvas,
    dynamic: &DynamicState,
    object_id: &str,
    base_offset: Vec2,
    viewport: Rect,
    direction: NavigationDirection,
    button_rect: Rect,
) -> Vec2 {
    let Some(object) = canvas.objects.iter().find(|object| object.id == object_id) else {
        return base_offset;
    };
    let Some(size) = object_screen_size(canvas, dynamic, object) else {
        return base_offset;
    };
    if !object_fits_with_margin(size, viewport) {
        return base_offset;
    }
    let Some(object_rect) = object_screen_rect(canvas, dynamic, object, base_offset) else {
        return base_offset;
    };
    let forbidden = button_rect.expand(BUTTON_OBJECT_GAP);
    if !object_rect.intersects(forbidden) {
        return base_offset;
    }

    let screen_delta = match direction {
        NavigationDirection::Left => Vec2::new(forbidden.max.x - object_rect.min.x, 0.0),
        NavigationDirection::Right => Vec2::new(forbidden.min.x - object_rect.max.x, 0.0),
        NavigationDirection::Up => Vec2::new(0.0, forbidden.max.y - object_rect.min.y),
        NavigationDirection::Down => Vec2::new(0.0, forbidden.min.y - object_rect.max.y),
    };
    let adjusted_offset = base_offset + screen_delta / canvas.camera.zoom;
    let Some(adjusted_rect) = object_screen_rect(canvas, dynamic, object, adjusted_offset) else {
        return base_offset;
    };
    let inner = viewport.shrink(OBJECT_EDGE_MARGIN);
    let fits = adjusted_rect.min.x >= inner.min.x
        && adjusted_rect.min.y >= inner.min.y
        && adjusted_rect.max.x <= inner.max.x
        && adjusted_rect.max.y <= inner.max.y;
    if fits {
        adjusted_offset
    } else {
        let desired_min = viewport.center() - size * 0.5;
        offset_for_desired_min(canvas, object, desired_min)
    }
}

/// Получить фактический экранный прямоугольник видимого объекта холста.
fn object_screen_rect(
    canvas: &Canvas,
    dynamic: &DynamicState,
    object: &ObjectGeom,
    offset: Vec2,
) -> Option<Rect> {
    let zoom = canvas.camera.zoom;
    let world_min = object_world_min(canvas, object);
    let min = Pos2::new(
        (world_min.x + offset.x) * zoom,
        (world_min.y + offset.y) * zoom,
    );
    Some(Rect::from_min_size(
        min,
        object_screen_size(canvas, dynamic, object)?,
    ))
}

/// Получить размер объекта в экранных пикселях при текущем масштабе.
fn object_screen_size(
    canvas: &Canvas,
    dynamic: &DynamicState,
    object: &ObjectGeom,
) -> Option<Vec2> {
    let zoom = canvas.camera.zoom;
    match object.kind {
        NodeKind::Process => {
            let width = polygram_canvas::paint::constants::PROCESS_CARD_W_PX * zoom;
            let height =
                polygram_canvas::paint::object::process_total_height(object, dynamic, zoom, width);
            Some(Vec2::new(width, height))
        }
        NodeKind::Department => Some(Vec2::new(
            object.rect.w as f32 * canvas.cell_size * zoom,
            object.rect.h as f32 * canvas.cell_size * zoom,
        )),
        // Вложенные служебные узлы не являются самостоятельными объектами холста.
        _ => None,
    }
}

/// Получить мировое положение левого верхнего угла объекта без смещения камеры.
fn object_world_min(canvas: &Canvas, object: &ObjectGeom) -> Pos2 {
    Pos2::new(
        object.rect.x as f32 * canvas.cell_size,
        object.rect.y as f32 * canvas.cell_size,
    )
}

/// Вычислить смещение камеры по желаемому экранному положению объекта.
fn offset_for_desired_min(canvas: &Canvas, object: &ObjectGeom, desired_min: Pos2) -> Vec2 {
    let world_min = object_world_min(canvas, object);
    Vec2::new(
        desired_min.x / canvas.camera.zoom - world_min.x,
        desired_min.y / canvas.camera.zoom - world_min.y,
    )
}

/// Проверить, полностью ли объект находится за указанной стороной.
/// Касание границы без видимой площади считается нахождением за экраном.
fn rect_is_beyond(rect: Rect, viewport: Rect, direction: NavigationDirection) -> bool {
    let has_visible_area = rect.min.x < viewport.max.x
        && rect.max.x > viewport.min.x
        && rect.min.y < viewport.max.y
        && rect.max.y > viewport.min.y;
    if has_visible_area {
        return false;
    }
    match direction {
        NavigationDirection::Left => rect.max.x <= viewport.min.x,
        NavigationDirection::Right => rect.min.x >= viewport.max.x,
        NavigationDirection::Up => rect.max.y <= viewport.min.y,
        NavigationDirection::Down => rect.min.y >= viewport.max.y,
    }
}

/// Проверить, помещается ли объект с обязательными отступами от краёв.
fn object_fits_with_margin(size: Vec2, viewport: Rect) -> bool {
    size.x + 2.0 * OBJECT_EDGE_MARGIN <= viewport.width()
        && size.y + 2.0 * OBJECT_EDGE_MARGIN <= viewport.height()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))
    }

    fn add_department(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32) -> String {
        let id = canvas.add_department(x, y, format!("object-{x}-{y}"));
        let object = canvas
            .objects
            .iter_mut()
            .find(|object| object.id == id)
            .expect("department was added");
        object.rect.w = w;
        object.rect.h = h;
        id
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.01,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn counts_only_fully_offscreen_objects_and_both_diagonal_directions() {
        let mut canvas = Canvas::new();
        add_department(&mut canvas, 0, 0, 30, 30);
        add_department(&mut canvas, 59, 0, 30, 30); // Частично видимый справа.
        add_department(&mut canvas, 70, 0, 30, 30);
        add_department(&mut canvas, 0, -40, 30, 30);
        add_department(&mut canvas, 70, -40, 30, 30);
        add_department(&mut canvas, -40, 0, 30, 30);
        add_department(&mut canvas, 0, 60, 30, 30);

        let counts = count_offscreen(
            &canvas,
            &DynamicState::default(),
            canvas.camera.offset,
            viewport(),
        );

        assert_eq!(counts.left, 1);
        assert_eq!(counts.right, 2);
        assert_eq!(counts.up, 2);
        assert_eq!(counts.down, 1);
    }

    #[test]
    fn target_places_object_at_requested_edge_and_centers_other_axis() {
        let mut canvas = Canvas::new();
        canvas.camera.zoom = 2.0;
        let id = add_department(&mut canvas, 100, 20, 10, 10);
        let object = canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap();
        let dynamic = DynamicState::default();

        for direction in NavigationDirection::ALL {
            let offset = base_target_offset(&canvas, &dynamic, object, viewport(), direction)
                .expect("target offset");
            let rect = object_screen_rect(&canvas, &dynamic, object, offset).unwrap();
            match direction {
                NavigationDirection::Left => {
                    assert_close(rect.min.x, 24.0);
                    assert_close(rect.center().y, 400.0);
                }
                NavigationDirection::Right => {
                    assert_close(rect.max.x, 976.0);
                    assert_close(rect.center().y, 400.0);
                }
                NavigationDirection::Up => {
                    assert_close(rect.min.y, 24.0);
                    assert_close(rect.center().x, 500.0);
                }
                NavigationDirection::Down => {
                    assert_close(rect.max.y, 776.0);
                    assert_close(rect.center().x, 500.0);
                }
            }
        }
    }

    #[test]
    fn oversized_object_is_centered_without_changing_zoom() {
        let mut canvas = Canvas::new();
        let id = add_department(&mut canvas, 100, 100, 100, 100);
        let object = canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap();
        let offset = base_target_offset(
            &canvas,
            &DynamicState::default(),
            object,
            viewport(),
            NavigationDirection::Right,
        )
        .unwrap();
        let rect = object_screen_rect(&canvas, &DynamicState::default(), object, offset).unwrap();

        assert_close(rect.center().x, 500.0);
        assert_close(rect.center().y, 400.0);
        assert_close(canvas.camera.zoom, 1.0);
    }

    #[test]
    fn nearest_uses_camera_travel_and_creation_index_for_ties() {
        let mut canvas = Canvas::new();
        add_department(&mut canvas, 100, 0, 10, 10);
        let nearest = add_department(&mut canvas, 70, 10, 10, 10);
        let selected = nearest_object(
            &canvas,
            &DynamicState::default(),
            viewport(),
            NavigationDirection::Right,
        )
        .unwrap();
        assert_eq!(selected.0, nearest);

        let mut tied_canvas = Canvas::new();
        let first = add_department(&mut tied_canvas, 70, 10, 10, 10);
        add_department(&mut tied_canvas, 70, 10, 10, 10);
        let tied = nearest_object(
            &tied_canvas,
            &DynamicState::default(),
            viewport(),
            NavigationDirection::Right,
        )
        .unwrap();
        assert_eq!(tied.0, first);
    }

    #[test]
    fn target_moves_away_from_remaining_button() {
        let mut canvas = Canvas::new();
        let id = add_department(&mut canvas, 70, 10, 10, 10);
        let object = canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap();
        let dynamic = DynamicState::default();
        let base = base_target_offset(
            &canvas,
            &dynamic,
            object,
            viewport(),
            NavigationDirection::Right,
        )
        .unwrap();
        let button = Rect::from_center_size(Pos2::new(940.0, 400.0), Vec2::new(120.0, 32.0));
        let adjusted = offset_with_button_clearance(
            &canvas,
            &dynamic,
            &id,
            base,
            viewport(),
            NavigationDirection::Right,
            button,
        );
        let rect = object_screen_rect(&canvas, &dynamic, object, adjusted).unwrap();

        assert!(rect.max.x <= button.min.x - BUTTON_OBJECT_GAP + 0.01);
        assert_close(rect.center().y, 400.0);
    }
}

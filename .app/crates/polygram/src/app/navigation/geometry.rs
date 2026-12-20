//! Геометрия навигации по объектам за пределами видимой области холста.

use egui::{Pos2, Rect, Vec2};
use polygram_canvas::{Canvas, NodeKind};
use polygram_core::{Direction, DynamicState, ObjectGeom};

use super::{NavigationDirection, OffscreenCounts, OBJECT_EDGE_MARGIN};

const FOCUS_VIEWPORT_MARGIN_PX: f32 = 32.0;
const PROCESS_FOCUS_METRIC_FONT_PX: f32 = 16.0;
/// At zoom 1, department titles are 20 px and remain readable without enlarging the frame.
const DEPARTMENT_STANDARD_ZOOM: f32 = 1.0;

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
    excluded_object_ids: &[String],
) -> Option<(String, Vec2)> {
    let mut best: Option<(f32, u32, String, Vec2)> = None;

    for object in &canvas.objects {
        if excluded_object_ids.contains(&object.id) {
            continue;
        }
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

fn centered_target_offset_at_zoom(
    canvas: &Canvas,
    dynamic: &DynamicState,
    object: &ObjectGeom,
    viewport: Rect,
    zoom: f32,
) -> Option<Vec2> {
    let size = object_screen_size_at_zoom(canvas, dynamic, object, zoom)?;
    Some(offset_for_desired_min(
        canvas,
        object,
        viewport.center() - size * 0.5,
        zoom,
    ))
}

/// Масштаб, необходимый для читаемого фокуса; крупный Отдел уменьшается до полного кадра.
pub(super) fn focused_zoom(canvas: &Canvas, object: &ObjectGeom, viewport: Rect) -> f32 {
    match object.kind {
        NodeKind::Process => {
            let readable_zoom = PROCESS_FOCUS_METRIC_FONT_PX
                / polygram_canvas::paint::constants::METRIC_TEXT_FONT_SIZE_PX;
            readable_zoom.clamp(0.1, 10.0)
        }
        NodeKind::Department => {
            let world_width = object.rect.w as f32 * canvas.cell_size;
            let world_height = object.rect.h as f32 * canvas.cell_size;
            let available_width = (viewport.width() - 2.0 * FOCUS_VIEWPORT_MARGIN_PX).max(1.0);
            let available_height = (viewport.height() - 2.0 * FOCUS_VIEWPORT_MARGIN_PX).max(1.0);
            let fit_zoom = (available_width / world_width.max(1.0))
                .min(available_height / world_height.max(1.0));
            DEPARTMENT_STANDARD_ZOOM.min(fit_zoom).clamp(0.1, 10.0)
        }
        _ => canvas.camera.zoom,
    }
}

/// Центрировать объект целиком, Контейнер или конкретную строку Показателя.
pub(super) fn focused_target_offset(
    canvas: &Canvas,
    dynamic: &DynamicState,
    object: &ObjectGeom,
    viewport: Rect,
    direction: Option<Direction>,
    entry_id: Option<&str>,
) -> Option<(f32, Vec2)> {
    let zoom = if direction.is_some() {
        canvas.camera.zoom
    } else {
        focused_zoom(canvas, object, viewport)
    };
    let offset = focused_target_offset_at_zoom(
        canvas, dynamic, object, viewport, zoom, direction, entry_id,
    )?;
    Some((zoom, offset))
}

fn focused_target_offset_at_zoom(
    canvas: &Canvas,
    dynamic: &DynamicState,
    object: &ObjectGeom,
    viewport: Rect,
    zoom: f32,
    direction: Option<Direction>,
    entry_id: Option<&str>,
) -> Option<Vec2> {
    let Some(direction) = direction else {
        return entry_id
            .is_none()
            .then(|| centered_target_offset_at_zoom(canvas, dynamic, object, viewport, zoom))
            .flatten();
    };
    if object.kind != NodeKind::Process {
        return None;
    }

    use polygram_canvas::paint::constants::{
        GROUP_GAP_PX, GROUP_LABEL_H_PX, PROCESS_BODY_TOP_PX, PROCESS_CARD_W_PX,
        PROCESS_HEADER_H_PX, ROW_GAP_PX, ROW_H_PX,
    };

    let request_y = PROCESS_HEADER_H_PX + PROCESS_BODY_TOP_PX;
    let request_height =
        polygram_canvas::paint::object::container_height(object.requests.len(), 1.0);
    let result_y = request_y + request_height + GROUP_GAP_PX;
    let (container_y, entries) = match direction {
        Direction::Request => (request_y, &object.requests),
        Direction::Result => (result_y, &object.results),
    };
    let relative_y = if let Some(entry_id) = entry_id {
        let row_index = entries.iter().position(|entry| entry.name == entry_id)? as f32;
        container_y
            + GROUP_LABEL_H_PX
            + ROW_GAP_PX
            + row_index * (ROW_H_PX + ROW_GAP_PX)
            + ROW_H_PX * 0.5
    } else {
        let height = polygram_canvas::paint::object::container_height(entries.len(), 1.0);
        container_y + height * 0.5
    };
    let world_min = object_world_min(canvas, object);
    let target_center = Pos2::new(
        world_min.x + PROCESS_CARD_W_PX * 0.5,
        world_min.y + relative_y,
    );
    Some(Vec2::new(
        viewport.center().x / zoom - target_center.x,
        viewport.center().y / zoom - target_center.y,
    ))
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
    Some(offset_for_desired_min(
        canvas,
        object,
        desired_min,
        canvas.camera.zoom,
    ))
}

/// Получить фактический экранный прямоугольник видимого объекта холста.
pub(super) fn object_screen_rect(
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
    object_screen_size_at_zoom(canvas, dynamic, object, canvas.camera.zoom)
}

fn object_screen_size_at_zoom(
    canvas: &Canvas,
    dynamic: &DynamicState,
    object: &ObjectGeom,
    zoom: f32,
) -> Option<Vec2> {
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
fn offset_for_desired_min(
    canvas: &Canvas,
    object: &ObjectGeom,
    desired_min: Pos2,
    zoom: f32,
) -> Vec2 {
    let world_min = object_world_min(canvas, object);
    Vec2::new(
        desired_min.x / zoom - world_min.x,
        desired_min.y / zoom - world_min.y,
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
    fn focused_process_uses_readable_metric_text_without_overzooming() {
        let mut canvas = Canvas::new();
        canvas.camera.zoom = 0.4;
        let id = canvas.add_process(140, 90, "target process");
        let process = canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .clone();
        let viewport = Rect::from_min_size(Pos2::new(40.0, 30.0), Vec2::new(1000.0, 800.0));

        let (zoom, offset) = focused_target_offset(
            &canvas,
            &DynamicState::default(),
            &process,
            viewport,
            None,
            None,
        )
        .expect("process focus");
        canvas.camera.zoom = zoom;
        let rect = object_screen_rect(&canvas, &DynamicState::default(), &process, offset)
            .expect("process screen bounds");

        assert_close(
            zoom * polygram_canvas::paint::constants::METRIC_TEXT_FONT_SIZE_PX,
            PROCESS_FOCUS_METRIC_FONT_PX,
        );
        assert_close(rect.center().x, viewport.center().x);
        assert_close(rect.center().y, viewport.center().y);
        assert!(zoom <= 1.25, "process focus should not overzoom: {zoom}");
    }

    #[test]
    fn focused_large_department_fits_viewport_but_small_department_keeps_standard_zoom() {
        let mut canvas = Canvas::new();
        let small_id = add_department(&mut canvas, 0, 0, 20, 20);
        let large_id = add_department(&mut canvas, 100, 100, 100, 100);
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0));
        let dynamic = DynamicState::default();
        let small = canvas
            .objects
            .iter()
            .find(|object| object.id == small_id)
            .unwrap()
            .clone();
        let large = canvas
            .objects
            .iter()
            .find(|object| object.id == large_id)
            .unwrap()
            .clone();

        assert_close(
            focused_zoom(&canvas, &small, viewport),
            DEPARTMENT_STANDARD_ZOOM,
        );
        let (zoom, offset) = focused_target_offset(&canvas, &dynamic, &large, viewport, None, None)
            .expect("department focus");
        assert!(zoom < DEPARTMENT_STANDARD_ZOOM);
        canvas.camera.zoom = zoom;
        let rect = object_screen_rect(&canvas, &dynamic, &large, offset)
            .expect("department screen bounds");

        assert!(rect.width() <= viewport.width() - 2.0 * FOCUS_VIEWPORT_MARGIN_PX + 0.01);
        assert!(rect.height() <= viewport.height() - 2.0 * FOCUS_VIEWPORT_MARGIN_PX + 0.01);
        assert_close(rect.center().x, viewport.center().x);
        assert_close(rect.center().y, viewport.center().y);
    }

    #[test]
    fn metric_focus_centers_the_selected_row_at_current_zoom() {
        use polygram_canvas::paint::constants::{
            GROUP_GAP_PX, GROUP_LABEL_H_PX, PROCESS_BODY_TOP_PX, PROCESS_HEADER_H_PX, ROW_GAP_PX,
            ROW_H_PX,
        };

        let mut canvas = Canvas::new();
        canvas.camera.zoom = 1.5;
        let process_id = canvas.add_process(140, 90, "target process");
        let process = canvas
            .objects
            .iter_mut()
            .find(|object| object.id == process_id)
            .unwrap();
        process.results = vec![
            polygram_core::EntryGeom {
                ix: 0,
                name: "views".to_owned(),
                title: "Просмотры".to_owned(),
                value: polygram_core::MetricValue::Null,
                supplied: polygram_core::MetricValue::Null,
                unit: String::new(),
                description: String::new(),
            },
            polygram_core::EntryGeom {
                ix: 1,
                name: "likes".to_owned(),
                title: "Лайки".to_owned(),
                value: polygram_core::MetricValue::Null,
                supplied: polygram_core::MetricValue::Null,
                unit: String::new(),
                description: String::new(),
            },
        ];
        let process = canvas
            .objects
            .iter()
            .find(|object| object.id == process_id)
            .unwrap();
        let viewport = Rect::from_min_size(Pos2::new(40.0, 30.0), Vec2::new(1000.0, 800.0));
        let (zoom, offset) = focused_target_offset(
            &canvas,
            &DynamicState::default(),
            process,
            viewport,
            Some(Direction::Result),
            Some("likes"),
        )
        .expect("metric focus");
        assert_close(zoom, canvas.camera.zoom);
        let world_min = object_world_min(&canvas, process);
        let result_y = PROCESS_HEADER_H_PX
            + PROCESS_BODY_TOP_PX
            + polygram_canvas::paint::object::container_height(0, 1.0)
            + GROUP_GAP_PX;
        let target_center = Pos2::new(
            world_min.x + polygram_canvas::paint::constants::PROCESS_CARD_W_PX * 0.5,
            world_min.y
                + result_y
                + GROUP_LABEL_H_PX
                + ROW_GAP_PX
                + ROW_H_PX
                + ROW_GAP_PX
                + ROW_H_PX * 0.5,
        );
        let screen_center = (target_center + offset) * canvas.camera.zoom;
        assert_close(screen_center.x, viewport.center().x);
        assert_close(screen_center.y, viewport.center().y);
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
            &[],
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
            &[],
        )
        .unwrap();
        assert_eq!(tied.0, first);
    }

    #[test]
    fn repeated_selection_skips_already_visited_targets() {
        let mut canvas = Canvas::new();
        let first = add_department(&mut canvas, 70, 10, 10, 10);
        let second = add_department(&mut canvas, 100, 0, 10, 10);
        let selected = nearest_object(
            &canvas,
            &DynamicState::default(),
            viewport(),
            NavigationDirection::Right,
            &[first],
        )
        .unwrap();

        assert_eq!(selected.0, second);
    }
}

//! Размещение кнопок навигации без перекрытия целевого объекта и друг друга.

use egui::{Color32, FontId, Pos2, Rect, Vec2};

use super::{navigation_label, NavigationDirection};

/// Отступ кнопки от края видимой области холста.
const BUTTON_EDGE_MARGIN: f32 = 12.0;
/// Высота кнопки навигации.
const BUTTON_HEIGHT: f32 = 32.0;
/// Минимальный зазор между объектом и кнопкой навигации.
pub(super) const BUTTON_OBJECT_GAP: f32 = 8.0;

/// Вычислить положение кнопки по центру стороны, а при пересечении
/// с препятствием — ближайшее свободное положение вдоль той же стороны.
/// Если свободного места нет, возвращает `None`, не допуская перекрытия.
pub(super) fn navigation_button_rect(
    ui: &egui::Ui,
    viewport: Rect,
    direction: NavigationDirection,
    count: usize,
    obstacles: &[Rect],
) -> Option<Rect> {
    let text_size = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(
                navigation_label(direction, count),
                FontId::proportional(14.0),
                Color32::WHITE,
            )
            .size()
    });
    let size = Vec2::new((text_size.x + 28.0).max(96.0), BUTTON_HEIGHT);
    let default_rect = default_navigation_button_rect(viewport, direction, size);
    place_navigation_button(default_rect, size, viewport, direction, obstacles)
}

/// Вычислить обычное положение кнопки по центру её стороны.
fn default_navigation_button_rect(
    viewport: Rect,
    direction: NavigationDirection,
    size: Vec2,
) -> Rect {
    let center = match direction {
        NavigationDirection::Left => Pos2::new(
            viewport.min.x + BUTTON_EDGE_MARGIN + size.x * 0.5,
            viewport.center().y,
        ),
        NavigationDirection::Right => Pos2::new(
            viewport.max.x - BUTTON_EDGE_MARGIN - size.x * 0.5,
            viewport.center().y,
        ),
        NavigationDirection::Up => Pos2::new(
            viewport.center().x,
            viewport.min.y + BUTTON_EDGE_MARGIN + size.y * 0.5,
        ),
        NavigationDirection::Down => Pos2::new(
            viewport.center().x,
            viewport.max.y - BUTTON_EDGE_MARGIN - size.y * 0.5,
        ),
    };
    Rect::from_center_size(center, size)
}

/// Найти ближайшее к обычному положение кнопки без пересечений.
/// Кандидаты строятся от границ препятствий, поэтому поиск не зависит
/// от шага экранной сетки и выполняется за константное число проверок.
fn place_navigation_button(
    default_rect: Rect,
    size: Vec2,
    viewport: Rect,
    direction: NavigationDirection,
    obstacles: &[Rect],
) -> Option<Rect> {
    if viewport.contains_rect(default_rect) && !collides(default_rect, obstacles) {
        return Some(default_rect);
    }

    let moves_horizontally = matches!(
        direction,
        NavigationDirection::Up | NavigationDirection::Down
    );
    let default_coordinate = if moves_horizontally {
        default_rect.min.x
    } else {
        default_rect.min.y
    };
    let (viewport_min, viewport_max, button_size) = if moves_horizontally {
        (viewport.min.x, viewport.max.x, size.x)
    } else {
        (viewport.min.y, viewport.max.y, size.y)
    };
    let preferred_min = viewport_min + BUTTON_EDGE_MARGIN;
    let preferred_max = viewport_max - BUTTON_EDGE_MARGIN - button_size;
    let mut candidates = vec![
        default_coordinate,
        preferred_min,
        preferred_max,
        viewport_min,
        viewport_max - button_size,
    ];
    for obstacle in obstacles {
        let (obstacle_min, obstacle_max) = if moves_horizontally {
            (obstacle.min.x, obstacle.max.x)
        } else {
            (obstacle.min.y, obstacle.max.y)
        };
        candidates.push(obstacle_min - button_size);
        candidates.push(obstacle_max);
    }
    candidates.retain(|coordinate| {
        coordinate.is_finite()
            && *coordinate >= viewport_min
            && *coordinate + button_size <= viewport_max
    });
    candidates.sort_by(|left, right| {
        let left_distance = (*left - default_coordinate).abs();
        let right_distance = (*right - default_coordinate).abs();
        left_distance
            .total_cmp(&right_distance)
            .then_with(|| left.total_cmp(right))
    });
    candidates.dedup_by(|left, right| left.to_bits() == right.to_bits());

    for coordinate in candidates {
        let min = if moves_horizontally {
            Pos2::new(coordinate, default_rect.min.y)
        } else {
            Pos2::new(default_rect.min.x, coordinate)
        };
        let candidate = Rect::from_min_size(min, size);
        if viewport.contains_rect(candidate) && !collides(candidate, obstacles) {
            return Some(candidate);
        }
    }

    // В экстремально малой области скрываем кнопку вместо перекрытия цели.
    None
}

/// Проверить пересечение прямоугольника с любым препятствием.
fn collides(rect: Rect, obstacles: &[Rect]) -> bool {
    obstacles
        .iter()
        .any(|obstacle| rects_overlap(rect, *obstacle))
}

/// Проверить пересечение с положительной площадью; касания границ допустимы.
fn rects_overlap(left: Rect, right: Rect) -> bool {
    left.min.x < right.max.x
        && left.max.x > right.min.x
        && left.min.y < right.max.y
        && left.max.y > right.min.y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_side_buttons_avoid_centered_target_and_each_other() {
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(650.0, 400.0));
        let target = Rect::from_min_size(Pos2::new(69.0, 52.0), Vec2::new(512.0, 296.0));
        let size = Vec2::new(96.0, BUTTON_HEIGHT);
        let mut obstacles = vec![target.expand(BUTTON_OBJECT_GAP)];
        let mut placed: Vec<Rect> = Vec::new();

        for direction in NavigationDirection::ALL {
            let default_rect = default_navigation_button_rect(viewport, direction, size);
            let rect = place_navigation_button(default_rect, size, viewport, direction, &obstacles)
                .expect("free button position");
            assert!(!rects_overlap(rect, target.expand(BUTTON_OBJECT_GAP)));
            for other in &placed {
                assert!(!rects_overlap(rect, other.expand(BUTTON_OBJECT_GAP)));
            }
            assert!(viewport.contains_rect(rect));
            obstacles.push(rect.expand(BUTTON_OBJECT_GAP));
            placed.push(rect);
        }
    }

    #[test]
    fn button_stays_centered_when_there_is_no_obstacle() {
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0));
        let size = Vec2::new(120.0, BUTTON_HEIGHT);
        let default_rect =
            default_navigation_button_rect(viewport, NavigationDirection::Right, size);
        let rect = place_navigation_button(
            default_rect,
            size,
            viewport,
            NavigationDirection::Right,
            &[],
        )
        .expect("button fits without obstacles");

        assert_eq!(rect, default_rect);
        assert_eq!(rect.center().y, viewport.center().y);
    }

    #[test]
    fn impossible_placement_returns_none_instead_of_overlap() {
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 60.0));
        let target = viewport;
        let size = Vec2::new(96.0, BUTTON_HEIGHT);
        let default_rect =
            default_navigation_button_rect(viewport, NavigationDirection::Right, size);
        let rect = place_navigation_button(
            default_rect,
            size,
            viewport,
            NavigationDirection::Right,
            &[target.expand(BUTTON_OBJECT_GAP)],
        );

        assert_eq!(rect, None);
    }
}

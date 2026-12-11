//! Цвета, градиенты и скруглённые клипы CSS-референса объектов.

use egui::{epaint::Vertex, Color32, Mesh, Painter, Pos2, Rect, Shape};

use super::status::StatusFlags;

/// Основной красный акцент #F87171.
pub const RED: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);
/// Основной жёлтый акцент #FBBF24.
pub const YELLOW: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
/// Нейтральный текст и точка #71717A.
pub const NEUTRAL: Color32 = Color32::from_rgb(0x71, 0x71, 0x7A);
/// Нейтральный акцент объекта #3F3F46.
pub const NEUTRAL_ACCENT: Color32 = Color32::from_rgb(0x3F, 0x3F, 0x46);
/// Основной текст #FFFFFF.
pub const TEXT: Color32 = Color32::WHITE;
/// Вторичный текст строки #D4D4D8.
pub const ROW_TEXT: Color32 = Color32::from_rgb(0xD4, 0xD4, 0xD8);
/// ID #A1A1AA.
pub const ID_TEXT: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xAA);
/// Граница #373839.
pub const BORDER: Color32 = Color32::from_rgb(0x37, 0x38, 0x39);
/// Строка #262627.
pub const ROW_BG: Color32 = Color32::from_rgb(0x26, 0x26, 0x27);
/// Процесс #222222.
pub const PROCESS_BG: Color32 = Color32::from_rgb(0x22, 0x22, 0x22);
/// Отдел #1E1E1E.
pub const DEPARTMENT_BG: Color32 = Color32::from_rgb(0x1E, 0x1E, 0x1E);

#[derive(Clone, Copy)]
enum GradientAxis {
    Horizontal,
    Vertical,
    DiagonalDownRight,
}

#[derive(Clone, Copy, Default)]
struct CornerRadii {
    top_left: f32,
    top_right: f32,
    bottom_right: f32,
    bottom_left: f32,
}

impl CornerRadii {
    fn uniform(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }

    fn top(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            ..Self::default()
        }
    }
}

fn rgba(r: u8, g: u8, b: u8, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn lerp(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    Color32::from_rgba_premultiplied(
        lerp(a.r(), b.r(), t),
        lerp(a.g(), b.g(), t),
        lerp(a.b(), b.b(), t),
        lerp(a.a(), b.a(), t),
    )
}

fn color_at(stops: &[(f32, Color32)], position: f32) -> Color32 {
    let position = position.clamp(0.0, 1.0);
    for pair in stops.windows(2) {
        let (start_pos, start) = pair[0];
        let (end_pos, end) = pair[1];
        if position <= end_pos {
            let t = (position - start_pos) / (end_pos - start_pos).max(f32::EPSILON);
            return lerp_color(start, end, t.clamp(0.0, 1.0));
        }
    }
    stops
        .last()
        .map(|stop| stop.1)
        .unwrap_or(Color32::TRANSPARENT)
}

fn gradient_position(rect: Rect, axis: GradientAxis, point: Pos2) -> f32 {
    match axis {
        GradientAxis::Horizontal => (point.x - rect.min.x) / rect.width(),
        GradientAxis::Vertical => (point.y - rect.min.y) / rect.height(),
        GradientAxis::DiagonalDownRight => {
            ((point.x - rect.min.x) + (point.y - rect.min.y)) / (rect.width() + rect.height())
        }
    }
}

/// Залить выпуклый многоугольник линейным градиентом.
fn paint_polygon_gradient(
    painter: &Painter,
    polygon: &[Pos2],
    gradient_rect: Rect,
    axis: GradientAxis,
    stops: &[(f32, Color32)],
) {
    if polygon.len() < 3 || gradient_rect.width() <= 0.0 || gradient_rect.height() <= 0.0 {
        return;
    }
    let center = polygon
        .iter()
        .fold(Pos2::ZERO, |sum, point| sum + point.to_vec2())
        / polygon.len() as f32;
    let color = |point: Pos2| color_at(stops, gradient_position(gradient_rect, axis, point));
    let mut mesh = Mesh::default();
    mesh.vertices
        .push(Vertex::untextured(center, color(center)));
    mesh.vertices.extend(
        polygon
            .iter()
            .copied()
            .map(|point| Vertex::untextured(point, color(point))),
    );
    for index in 0..polygon.len() {
        mesh.indices.extend_from_slice(&[
            0,
            (index + 1) as u32,
            ((index + 1) % polygon.len() + 1) as u32,
        ]);
    }
    painter.add(Shape::mesh(mesh));
}

fn push_arc(points: &mut Vec<Pos2>, center: Pos2, radius: f32, start_angle: f32, end_angle: f32) {
    const SEGMENTS: usize = 12;
    if radius <= 0.0 {
        return;
    }
    for step in 1..=SEGMENTS {
        let angle = start_angle + (end_angle - start_angle) * step as f32 / SEGMENTS as f32;
        points.push(center + radius * egui::Vec2::new(angle.cos(), angle.sin()));
    }
}

/// Контур скруглённого прямоугольника без самопересечений.
fn rounded_rectangle_points(rect: Rect, radii: CornerRadii) -> Vec<Pos2> {
    let max_radius = rect.width().min(rect.height()).max(0.0) / 2.0;
    let clamp = |radius: f32| radius.clamp(0.0, max_radius);
    let tl = clamp(radii.top_left);
    let tr = clamp(radii.top_right);
    let br = clamp(radii.bottom_right);
    let bl = clamp(radii.bottom_left);
    let x = rect.min.x;
    let y = rect.min.y;
    let right = rect.max.x;
    let bottom = rect.max.y;
    let mut points = vec![Pos2::new(x + tl, y), Pos2::new(right - tr, y)];
    push_arc(
        &mut points,
        Pos2::new(right - tr, y + tr),
        tr,
        -std::f32::consts::FRAC_PI_2,
        0.0,
    );
    points.push(Pos2::new(right, bottom - br));
    push_arc(
        &mut points,
        Pos2::new(right - br, bottom - br),
        br,
        0.0,
        std::f32::consts::FRAC_PI_2,
    );
    points.push(Pos2::new(x + bl, bottom));
    push_arc(
        &mut points,
        Pos2::new(x + bl, bottom - bl),
        bl,
        std::f32::consts::FRAC_PI_2,
        std::f32::consts::PI,
    );
    points.push(Pos2::new(x, y + tl));
    push_arc(
        &mut points,
        Pos2::new(x + tl, y + tl),
        tl,
        std::f32::consts::PI,
        3.0 * std::f32::consts::FRAC_PI_2,
    );
    points
}

/// Sutherland–Hodgman: отсечь выпуклый контур одной вертикальной границей.
fn clip_vertical(points: &[Pos2], boundary: f32, keep_right: bool) -> Vec<Pos2> {
    let inside = |point: Pos2| {
        if keep_right {
            point.x >= boundary
        } else {
            point.x <= boundary
        }
    };
    let mut output = Vec::new();
    if points.is_empty() {
        return output;
    }
    let mut previous = *points.last().unwrap();
    for &current in points {
        let current_inside = inside(current);
        let previous_inside = inside(previous);
        if current_inside != previous_inside {
            let denominator = current.x - previous.x;
            if denominator.abs() > f32::EPSILON {
                let t = (boundary - previous.x) / denominator;
                output.push(previous + (current - previous) * t);
            }
        }
        if current_inside {
            output.push(current);
        }
        previous = current;
    }
    output
}

fn clip_to_vertical_strip(points: &[Pos2], left: f32, right: f32) -> Vec<Pos2> {
    clip_vertical(&clip_vertical(points, left, true), right, false)
}

/// Цвет inline-иконки: красный имеет приоритет при смешанном состоянии.
pub fn status_color(flags: StatusFlags) -> Color32 {
    if flags.waiting {
        RED
    } else if flags.surplus {
        YELLOW
    } else {
        ID_TEXT
    }
}

/// Полный RGB совпадает с inline-иконкой; прозрачность применяется отдельно.
pub fn watermark_style(flags: StatusFlags, is_department: bool) -> (Color32, u8) {
    let alpha = if is_department {
        31 // 0.12
    } else if flags.waiting {
        31 // 0.12
    } else if flags.surplus {
        28 // 0.11
    } else {
        33 // 0.13
    };
    (status_color(flags), alpha)
}

/// Диагональный фон процесса или отдела, обрезанный по скруглению карточки.
pub fn paint_card_background(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    base: Color32,
    flags: StatusFlags,
) {
    painter.rect_filled(rect, radius, base);
    if !flags.waiting && !flags.surplus {
        return;
    }
    let department = base == DEPARTMENT_BG;
    let (start_alpha, end_alpha) = if department {
        (0.045, 0.045)
    } else {
        (0.05, 0.05)
    };
    let start = if flags.waiting {
        rgba(239, 68, 68, start_alpha)
    } else {
        rgba(251, 191, 36, 0.045)
    };
    let end = if flags.surplus {
        rgba(251, 191, 36, end_alpha)
    } else {
        rgba(239, 68, 68, if department { start_alpha } else { 0.04 })
    };
    paint_polygon_gradient(
        painter,
        &rounded_rectangle_points(rect, CornerRadii::uniform(radius)),
        rect,
        GradientAxis::DiagonalDownRight,
        &[(0.0, start), (0.45, base), (1.0, end)],
    );
}

/// Горизонтальный фон шапки со скруглением верхних углов карточки.
/// Для полноразмерной обложки скругляются и нижние углы.
pub fn paint_header_background(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    round_bottom: bool,
    flags: StatusFlags,
) {
    let (left, right) = if !flags.waiting && !flags.surplus {
        (rgba(38, 38, 40, 0.9), rgba(161, 161, 170, 0.08))
    } else if flags.surplus && !flags.waiting {
        (rgba(38, 38, 40, 0.9), rgba(251, 191, 36, 0.08))
    } else {
        (rgba(36, 36, 38, 0.92), rgba(248, 113, 113, 0.09))
    };
    let radii = if round_bottom {
        CornerRadii::uniform(radius)
    } else {
        CornerRadii::top(radius)
    };
    paint_polygon_gradient(
        painter,
        &rounded_rectangle_points(rect, radii),
        rect,
        GradientAxis::Horizontal,
        &[(0.0, left), (1.0, right)],
    );
    if !round_bottom {
        painter.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            (1.0, rgba(255, 255, 255, 0.06)),
        );
    }
}

fn accent_colors(flags: StatusFlags, selected: bool) -> (Color32, Color32) {
    if selected {
        return (TEXT, TEXT);
    }
    match (flags.waiting, flags.surplus) {
        (true, true) => (RED, YELLOW),
        (true, false) => (RED, RED),
        (false, true) => (YELLOW, YELLOW),
        (false, false) => (NEUTRAL_ACCENT, NEUTRAL_ACCENT),
    }
}

fn paint_clipped_left_accent(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    width: f32,
    top: Color32,
    bottom: Color32,
) {
    let rounded = rounded_rectangle_points(rect, CornerRadii::uniform(radius));
    let strip = clip_to_vertical_strip(&rounded, rect.min.x, rect.min.x + width.min(rect.width()));
    paint_polygon_gradient(
        painter,
        &strip,
        rect,
        GradientAxis::Vertical,
        &[(0.0, top), (1.0, bottom)],
    );
}

/// Псевдоэлемент поверх карточки: полоса обрезается по её скруглённому контуру.
pub fn paint_left_accent(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    width: f32,
    flags: StatusFlags,
    selected: bool,
) {
    let (top, bottom) = accent_colors(flags, selected);
    paint_clipped_left_accent(painter, rect, radius, width, top, bottom);
}

/// Акцент строки показателя; при выделении он становится белым.
pub fn paint_row_accent(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    width: f32,
    color: Color32,
    selected: bool,
) {
    let color = if selected { TEXT } else { color };
    paint_clipped_left_accent(painter, rect, radius, width, color, color);
}

/// Цвета конкретной строки показателя.
pub fn row_status_colors(
    status: polygram_core::StatusCode,
) -> (Color32, Color32, Option<(&'static str, Color32, Color32)>) {
    match status {
        polygram_core::StatusCode::Expected | polygram_core::StatusCode::InProgress => (
            rgba(239, 68, 68, 0.06),
            RED,
            Some(("Ожидание", rgba(239, 68, 68, 0.16), RED)),
        ),
        polygram_core::StatusCode::Surplus => (
            rgba(251, 191, 36, 0.06),
            YELLOW,
            Some(("Избыток", rgba(251, 191, 36, 0.16), YELLOW)),
        ),
        polygram_core::StatusCode::Ok => (ROW_BG, NEUTRAL, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_accent_has_reference_endpoints_and_selected_is_white() {
        let flags = StatusFlags {
            waiting: true,
            surplus: true,
        };
        assert_eq!(accent_colors(flags, false), (RED, YELLOW));
        assert_eq!(accent_colors(flags, true), (TEXT, TEXT));
        assert_eq!(accent_colors(StatusFlags::default(), true), (TEXT, TEXT));
    }

    #[test]
    fn watermark_uses_opaque_inline_rgb_and_exact_alpha() {
        let cases = [
            (
                StatusFlags {
                    waiting: true,
                    surplus: false,
                },
                false,
                (RED, 31),
            ),
            (
                StatusFlags {
                    waiting: false,
                    surplus: true,
                },
                false,
                (YELLOW, 28),
            ),
            (StatusFlags::default(), false, (ID_TEXT, 33)),
            (
                StatusFlags {
                    waiting: false,
                    surplus: true,
                },
                true,
                (YELLOW, 31),
            ),
            (StatusFlags::default(), true, (ID_TEXT, 31)),
        ];
        for (flags, department, expected) in cases {
            let (color, alpha) = watermark_style(flags, department);
            assert_eq!(color, expected.0);
            assert_eq!(color.a(), 255, "SVG color must be opaque");
            assert_eq!(alpha, expected.1);
        }
    }

    #[test]
    fn header_and_accent_follow_rounded_card_contour() {
        let rect = Rect::from_min_size(Pos2::new(10.0, 20.0), egui::Vec2::new(100.0, 80.0));
        let rounded = rounded_rectangle_points(rect, CornerRadii::uniform(8.0));
        assert!(!rounded.contains(&rect.right_top()));
        assert!(rounded.contains(&Pos2::new(rect.max.x, rect.min.y + 8.0)));
        let strip = clip_to_vertical_strip(&rounded, rect.min.x, rect.min.x + 3.0);
        assert!(strip
            .iter()
            .all(|point| point.x >= rect.min.x && point.x <= rect.min.x + 3.0));
        assert!(strip
            .iter()
            .all(|point| point.y > rect.min.y && point.y < rect.max.y));
    }
}

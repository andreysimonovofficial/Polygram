use egui::{Color32, Painter, Pos2, Rect};

use crate::{Camera, Theme};

pub(super) fn paint_background(
    painter: &Painter,
    clip_rect: Rect,
    theme: &Theme,
    camera: &Camera,
    cell_size: f32,
) {
    painter.rect_filled(clip_rect, 0.0, theme.bg);

    const FADE_ZOOM_MAX: f32 = 1.0;
    const FADE_ZOOM_MIN: f32 = 0.2;
    let zoom = camera.zoom;
    let offset = camera.offset;
    let cell_px = cell_size * zoom;
    let alpha = ((zoom - FADE_ZOOM_MIN) / (FADE_ZOOM_MAX - FADE_ZOOM_MIN)).clamp(0.0, 1.0);
    if !(alpha > 0.0) {
        return;
    }

    let grid_color = theme.grid_color;
    let color = Color32::from_rgba_unmultiplied(
        grid_color.r(),
        grid_color.g(),
        grid_color.b(),
        (255.0 * alpha) as u8,
    );
    let dot_radius_px = (theme.dot_radius_world * cell_px).max(0.5);
    let min_cx = ((clip_rect.min.x / zoom - offset.x) / cell_size).floor() as i32;
    let max_cx = ((clip_rect.max.x / zoom - offset.x) / cell_size).ceil() as i32;
    let min_cy = ((clip_rect.min.y / zoom - offset.y) / cell_size).floor() as i32;
    let max_cy = ((clip_rect.max.y / zoom - offset.y) / cell_size).ceil() as i32;

    for column in min_cx..=max_cx {
        let sx = (column as f32 * cell_size + offset.x) * zoom;
        for row in min_cy..=max_cy {
            let sy = (row as f32 * cell_size + offset.y) * zoom;
            painter.circle_filled(Pos2::new(sx, sy), dot_radius_px, color);
        }
    }
}

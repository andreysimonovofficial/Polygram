use egui::{
    epaint::Mesh, pos2, Color32, ColorImage, Painter, Rect, TextureHandle, TextureOptions,
    TextureWrapMode,
};

use crate::{Camera, Theme};

/// Сетка точек карты. Точек на отдалённой карте десятки тысяч, поэтому рисуется
/// одна повторяющаяся картинка с несколькими точками, а не каждая точка.
#[derive(Default)]
pub struct DotGrid {
    drawn: Option<(Tile, TextureHandle)>,
}

/// Картинка в пикселях экрана: `side` × `side`, точек в ряду — `dots`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tile {
    side: usize,
    dots: usize,
    radius: f32,
}

impl Tile {
    /// На меньшей картинке округление её стороны до пикселя сдвигало бы точки заметно.
    const LEAST: f32 = 64.0;
    const MOST_DOTS: f32 = 64.0;

    fn new(step: f32, radius: f32) -> Self {
        let dots = (Self::LEAST / step).ceil().clamp(1.0, Self::MOST_DOTS);
        Self {
            side: (dots * step).round().max(1.0) as usize,
            dots: dots as usize,
            radius,
        }
    }

    fn image(self) -> ColorImage {
        let step = self.side as f32 / self.dots as f32;
        let near = |pixel: usize| {
            let along = (pixel as f32 + 0.5) % step;
            along - step / 2.0
        };
        let mut pixels = Vec::with_capacity(self.side * self.side);
        for y in 0..self.side {
            for x in 0..self.side {
                let cover = (self.radius + 0.5 - near(x).hypot(near(y))).clamp(0.0, 1.0);
                pixels.push(Color32::from_white_alpha((cover * 255.0).round() as u8));
            }
        }
        ColorImage::new([self.side, self.side], pixels)
    }
}

pub(super) fn paint_background(
    painter: &Painter,
    clip_rect: Rect,
    theme: &Theme,
    camera: &Camera,
    cell_size: f32,
    grid: &mut DotGrid,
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
    let scale = painter.pixels_per_point();
    let tile = Tile::new(cell_px * scale, dot_radius_px * scale);
    let texture = match &mut grid.drawn {
        Some((known, texture)) => {
            if *known != tile {
                texture.set(tile.image(), OPTIONS);
                *known = tile;
            }
            texture.id()
        }
        None => {
            let texture = painter
                .ctx()
                .load_texture("map-dots", tile.image(), OPTIONS);
            grid.drawn.insert((tile, texture)).1.id()
        }
    };
    // Точка стоит в середине своей клетки картинки, а на карте — в углу клетки сетки.
    let across = |x: f32| ((x / zoom - offset.x) / cell_size + 0.5) / tile.dots as f32;
    let down = |y: f32| ((y / zoom - offset.y) / cell_size + 0.5) / tile.dots as f32;
    let corner = pos2(across(clip_rect.min.x), down(clip_rect.min.y));
    let whole = corner.floor().to_vec2();
    let uv = Rect::from_min_max(
        corner - whole,
        pos2(across(clip_rect.max.x), down(clip_rect.max.y)) - whole,
    );
    let mut mesh = Mesh::with_texture(texture);
    mesh.add_rect_with_uv(clip_rect, uv, color);
    painter.add(mesh);
}

const OPTIONS: TextureOptions = TextureOptions {
    wrap_mode: TextureWrapMode::Repeat,
    ..TextureOptions::LINEAR
};

#[cfg(test)]
mod tests {
    use super::Tile;

    #[test]
    fn every_dot_of_the_tile_keeps_its_place_and_size() {
        for step in [3.5_f32, 6.4, 16.0, 27.3, 64.0, 112.0] {
            let radius = (step * 0.04).max(0.5);
            let tile = Tile::new(step, radius);
            assert!(tile.side <= 130, "{step}: {tile:?}");
            // Растяжение картинки до точного шага не сдвигает её точки заметно.
            assert!(
                (tile.side as f32 / tile.dots as f32 - step).abs() * tile.dots as f32 <= 0.5,
                "{step}: {tile:?}"
            );
            let image = tile.image();
            let cover: f32 = image
                .pixels
                .iter()
                .map(|pixel| f32::from(pixel.a()) / 255.0)
                .sum();
            let one = cover / (tile.dots * tile.dots) as f32;
            let circle = std::f32::consts::PI * radius * radius;
            assert!((one - circle).abs() < 0.45, "{step}: {one} вместо {circle}");
        }
    }
}

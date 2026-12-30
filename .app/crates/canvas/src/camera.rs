//! Камера холста: смещение и зум.

use egui::Vec2;

/// Camera of the canvas: offset and zoom.
#[derive(Clone, Copy, Debug, Default)]
pub struct Camera {
    /// Camera offset in world coordinates.
    pub offset: Vec2,
    /// Zoom factor.
    pub zoom: f32,
}

impl Camera {
    /// Creates a new camera with zero offset and zoom 1.0.
    pub fn new() -> Self {
        Self {
            offset: Vec2::ZERO,
            zoom: 1.0,
        }
    }

    /// Сдвигает карту вслед за мышью. На отдалённой карте она идёт точно за курсором:
    /// иначе через большие расстояния пришлось бы тащить её много раз.
    pub fn pan(&mut self, mouse: Vec2) {
        self.offset += mouse / self.zoom.min(1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zoomed_out_map_follows_the_cursor() {
        for zoom in [1.0, 0.5, 0.1] {
            let mut camera = Camera {
                zoom,
                ..Camera::new()
            };
            camera.pan(Vec2::new(100.0, -40.0));
            let on_screen = camera.offset * zoom;
            assert!(
                (on_screen - Vec2::new(100.0, -40.0)).length() < 0.001,
                "{zoom}: {on_screen:?}"
            );
        }
        // Вблизи всё как прежде.
        let mut camera = Camera {
            zoom: 4.0,
            ..Camera::new()
        };
        camera.pan(Vec2::new(100.0, 0.0));
        assert_eq!(camera.offset, Vec2::new(100.0, 0.0));
    }
}

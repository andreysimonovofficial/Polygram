use egui::Pos2;

use crate::Camera;

pub(crate) fn cell_to_screen(camera: &Camera, cell_size: f32, cell_x: i32, cell_y: i32) -> Pos2 {
    Pos2::new(
        (cell_x as f32 * cell_size + camera.offset.x) * camera.zoom,
        (cell_y as f32 * cell_size + camera.offset.y) * camera.zoom,
    )
}

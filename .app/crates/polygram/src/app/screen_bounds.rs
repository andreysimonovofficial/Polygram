use crate::app::interaction::overlap_notification::ScreenCellBounds;
use crate::app::PolygramApp;

pub(super) fn screen_cell_bounds(app: &PolygramApp, clip: egui::Rect) -> ScreenCellBounds {
    let camera = &app.canvas.camera;
    let cell_size = app.canvas.cell_size;
    let world_left = camera.offset.x + clip.left() / camera.zoom;
    let world_right = camera.offset.x + clip.right() / camera.zoom;
    let world_top = camera.offset.y + clip.top() / camera.zoom;
    let world_bottom = camera.offset.y + clip.bottom() / camera.zoom;
    ScreenCellBounds {
        min_x: (world_left / cell_size).floor() as i32,
        max_x: (world_right / cell_size).ceil() as i32,
        min_y: (world_top / cell_size).floor() as i32,
        max_y: (world_bottom / cell_size).ceil() as i32,
    }
}

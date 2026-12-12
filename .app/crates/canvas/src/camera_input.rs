use egui::{Context, PointerButton, Pos2, Response};

use crate::Canvas;

impl Canvas {
    /// Обработка камеры холста: зум колёсиком мыши к курсору и
    /// панорамирование правой или средней кнопкой мыши.
    pub fn handle_camera(&mut self, ctx: &Context, canvas_response: &Response, ui: &egui::Ui) {
        if !canvas_response.hovered() {
            return;
        }

        let scroll = ctx.input(|input| input.smooth_scroll_delta());
        if scroll.y.abs() > 0.001 {
            if let Some(cursor) = ctx.pointer_hover_pos() {
                let old_zoom = self.camera.zoom;
                let world_cursor = Pos2::new(
                    (cursor.x / old_zoom - self.camera.offset.x) / self.cell_size,
                    (cursor.y / old_zoom - self.camera.offset.y) / self.cell_size,
                );
                let factor = (scroll.y * 0.01).exp();
                let new_zoom = (old_zoom * factor).clamp(0.1, 10.0);
                if new_zoom != old_zoom {
                    self.camera.offset.x = cursor.x / new_zoom - world_cursor.x * self.cell_size;
                    self.camera.offset.y = cursor.y / new_zoom - world_cursor.y * self.cell_size;
                    self.camera.zoom = new_zoom;
                    ctx.request_repaint();
                }
            }
        }

        if canvas_response.dragged_by(PointerButton::Secondary)
            || canvas_response.dragged_by(PointerButton::Middle)
        {
            let delta = ui.input(|input| input.pointer.delta());
            if delta.x != 0.0 || delta.y != 0.0 {
                self.camera.offset += delta;
                ctx.request_repaint();
            }
        }

        if canvas_response.drag_stopped_by(PointerButton::Secondary)
            || canvas_response.drag_stopped_by(PointerButton::Middle)
        {
            self.camera.offset.x = (self.camera.offset.x / self.cell_size).round() * self.cell_size;
            self.camera.offset.y = (self.camera.offset.y / self.cell_size).round() * self.cell_size;
            ctx.request_repaint();
        }
    }
}

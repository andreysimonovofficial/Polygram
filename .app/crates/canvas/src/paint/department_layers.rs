use std::collections::HashSet;

use egui::{Pos2, Rect, Vec2};
use polygram_core::DynamicState;

use crate::paint::cover_geometry::department_cover_rect;
use crate::selection::department_is_revealed;
use crate::{Canvas, NodeKind};

impl Canvas {
    pub(super) fn paint_department_frames(
        &self,
        ui: &mut egui::Ui,
        dynamic: &DynamicState,
        selected_objects: &[String],
        drag_visual: Option<(Vec2, &HashSet<String>)>,
        pointer_pos: Option<Pos2>,
    ) {
        let painter = ui.painter();
        let clip_rect = ui.clip_rect();
        let cell_px = self.cell_px();
        let zoom = self.camera.zoom;

        for object in &self.objects {
            if object.kind != NodeKind::Department {
                continue;
            }
            let rect = &object.rect;
            let mut screen_pos = self.cell_to_screen(rect.x, rect.y);
            if let Some((shift, ids)) = &drag_visual {
                if ids.contains(&object.id) {
                    screen_pos += *shift;
                }
            }
            let rect_px = Rect::from_min_size(
                screen_pos,
                Vec2::new(rect.w as f32 * cell_px, rect.h as f32 * cell_px),
            );
            if !rect_px.intersects(clip_rect) {
                continue;
            }
            let is_selected = selected_objects.iter().any(|id| id == &object.id);
            let is_hovered = pointer_pos.map_or(false, |position| rect_px.contains(position));
            let is_revealed =
                is_hovered || department_is_revealed(&self.objects, &object.id, selected_objects);
            if !is_revealed {
                continue;
            }
            if self.department_covered_by_cover(pointer_pos, object, selected_objects) {
                continue;
            }
            let process_count = self
                .objects
                .iter()
                .filter(|candidate| {
                    candidate.kind == NodeKind::Process
                        && candidate.parent.as_ref() == Some(&object.id)
                })
                .count();
            crate::paint_department_frame(
                painter,
                ui,
                object,
                &self.objects,
                rect_px,
                zoom,
                &self.theme,
                is_revealed,
                is_selected,
                process_count,
                dynamic,
            );
        }
    }

    pub(super) fn paint_department_covers(
        &self,
        ui: &mut egui::Ui,
        dynamic: &DynamicState,
        selected_objects: &[String],
        drag_visual: Option<(Vec2, &HashSet<String>)>,
        pointer_pos: Option<Pos2>,
    ) {
        let painter = ui.painter();
        let clip_rect = ui.clip_rect();
        let cell_px = self.cell_px();
        let zoom = self.camera.zoom;

        for object in &self.objects {
            if object.kind != NodeKind::Department {
                continue;
            }
            let rect = &object.rect;
            let mut screen_pos = self.cell_to_screen(rect.x, rect.y);
            if let Some((shift, ids)) = &drag_visual {
                if ids.contains(&object.id) {
                    screen_pos += *shift;
                }
            }
            let rect_px = Rect::from_min_size(
                screen_pos,
                Vec2::new(rect.w as f32 * cell_px, rect.h as f32 * cell_px),
            );
            if !rect_px.intersects(clip_rect) {
                continue;
            }
            let is_hovered = pointer_pos.map_or(false, |position| rect_px.contains(position));
            let is_selected = selected_objects.iter().any(|id| id == &object.id);
            let is_revealed =
                is_hovered || department_is_revealed(&self.objects, &object.id, selected_objects);
            if is_revealed {
                continue;
            }
            let cover_rect = department_cover_rect(rect_px, zoom);
            if !cover_rect.intersects(clip_rect) {
                continue;
            }
            if self.department_covered_by_cover(pointer_pos, object, selected_objects) {
                continue;
            }
            let process_count = self
                .objects
                .iter()
                .filter(|candidate| {
                    candidate.kind == NodeKind::Process
                        && candidate.parent.as_ref() == Some(&object.id)
                })
                .count();
            crate::paint_department_frame(
                painter,
                ui,
                object,
                &self.objects,
                cover_rect,
                zoom,
                &self.theme,
                false,
                is_selected,
                process_count,
                dynamic,
            );
        }
    }
}

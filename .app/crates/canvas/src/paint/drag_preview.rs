use std::collections::HashSet;

use egui::{Pos2, Rect, Vec2};
use polygram_core::DynamicState;

use crate::parent_width::parent_department_screen_width;
use crate::{Canvas, Direction, EntryGeom, NodeKind, ObjectGeom};

impl Canvas {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_drag_previews(
        &self,
        ui: &mut egui::Ui,
        dynamic: &DynamicState,
        pointer_pos: Option<Pos2>,
        drag_visual_object: Option<(&ObjectGeom, Pos2)>,
        drag_visual_metric: Option<(&str, Direction, &str, f32, Pos2)>,
        drag_visual_container: Option<(&str, Direction, Vec<EntryGeom>, f32, f32, Pos2)>,
    ) {
        let painter = ui.painter();
        let clip_rect = ui.clip_rect();
        let zoom = self.camera.zoom;
        let cell_px = self.cell_px();

        if let Some((object, copy_pos)) = drag_visual_object {
            if object.kind == NodeKind::Process {
                let card_w = 512.0 * zoom;
                let card_h = super::object::process_total_height(object, dynamic, zoom, card_w);
                let rect_px = Rect::from_min_size(copy_pos, Vec2::new(card_w, card_h));
                if rect_px.intersects(clip_rect) {
                    let _ = super::object::paint_process(
                        ui,
                        painter,
                        object,
                        dynamic,
                        &self.theme,
                        rect_px.min.x,
                        rect_px.min.y,
                        card_w,
                        parent_department_screen_width(object, &self.objects, cell_px),
                        zoom,
                        pointer_pos,
                        false,
                        false,
                        None,
                        &HashSet::new(),
                        None,
                    );
                }
            }
        }

        if let Some((object_id, direction, name, row_w, copy_pos)) = drag_visual_metric {
            let rect = Rect::from_min_size(
                copy_pos,
                Vec2::new(row_w, super::constants::ROW_H_PX * zoom),
            );
            let entry = self
                .objects
                .iter()
                .find(|object| object.id == object_id)
                .and_then(|object| {
                    let entries = match direction {
                        Direction::Request => &object.requests,
                        Direction::Result => &object.results,
                    };
                    entries.iter().find(|entry| entry.name == name)
                });
            if rect.intersects(clip_rect) {
                if let Some(entry) = entry {
                    super::row::paint_metric_row(
                        painter, rect, entry, dynamic, zoom, false, direction,
                    );
                }
            }
        }

        if let Some((_object_id, direction, entries, width, height, copy_pos)) =
            drag_visual_container
        {
            let group_rect = Rect::from_min_size(copy_pos, Vec2::new(width, height));
            if group_rect.intersects(clip_rect) {
                painter.rect_filled(group_rect, 6.0 * zoom, super::style::PROCESS_BG);
                let label_rect = Rect::from_min_size(
                    copy_pos,
                    Vec2::new(width, super::constants::GROUP_LABEL_H_PX * zoom),
                );
                super::container::paint_container_header(
                    painter,
                    label_rect,
                    direction,
                    entries.len(),
                    zoom,
                );
                let mut row_y = label_rect.max.y + super::constants::ROW_GAP_PX * zoom;
                for entry in &entries {
                    let row_rect = Rect::from_min_size(
                        Pos2::new(copy_pos.x, row_y),
                        Vec2::new(width, super::constants::ROW_H_PX * zoom),
                    );
                    if row_rect.intersects(clip_rect) {
                        super::row::paint_metric_row(
                            painter, row_rect, entry, dynamic, zoom, false, direction,
                        );
                    }
                    row_y += (super::constants::ROW_H_PX + super::constants::ROW_GAP_PX) * zoom;
                }
            }
        }
    }
}

use std::collections::{HashMap, HashSet};

use egui::{Pos2, Rect, Vec2};
use polygram_core::DynamicState;

use crate::parent_width::parent_department_screen_width;
use crate::selection::department_is_revealed;
use crate::{Canvas, NodeKind, ObjectGeom};

impl Canvas {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_process_cards(
        &mut self,
        ui: &mut egui::Ui,
        dynamic: &DynamicState,
        selected_objects: &[String],
        drag_visual: Option<(Vec2, &HashSet<String>)>,
        pointer_pos: Option<Pos2>,
        is_overlap: &[bool],
        overlap_targets: &HashMap<usize, (i32, i32)>,
        highlighted_entries: &HashSet<u32>,
    ) -> Vec<usize> {
        let painter = ui.painter();
        let clip_rect = ui.clip_rect();
        let cell_px = self.cell_px();
        let zoom = self.camera.zoom;
        let mut process_cover_indices = Vec::new();

        for (index, object) in self.objects.iter().enumerate() {
            if object.kind != NodeKind::Process {
                continue;
            }
            if process_hidden_by_cover(self, object, selected_objects, drag_visual, pointer_pos) {
                continue;
            }

            let mut screen_pos = self.cell_to_screen(object.rect.x, object.rect.y);
            if let Some((shift, ids)) = &drag_visual {
                if ids.contains(&object.id) {
                    screen_pos += *shift;
                }
            }
            let card_w = 512.0 * zoom;
            let card_h = super::object::process_total_height(object, dynamic, zoom, card_w);
            let rect_px = Rect::from_min_size(screen_pos, Vec2::new(card_w, card_h));
            if !rect_px.intersects(clip_rect) {
                continue;
            }
            let is_selected = selected_objects.iter().any(|id| id == &object.id);
            let is_hovered = pointer_pos.is_some_and(|position| rect_px.contains(position));
            if super::cover_geometry::should_show_cover(is_hovered, is_selected) {
                process_cover_indices.push(index);
                continue;
            }
            let result = super::object::paint_process(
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
                is_selected,
                is_overlap[index],
                overlap_targets.get(&index).copied(),
                highlighted_entries,
                self.selected_container
                    .as_ref()
                    .and_then(|(id, direction)| (id == &object.id).then_some(*direction)),
            );
            self.add_metric_hotspots.extend(result.add_hotspots);
            self.container_menu_hotspots.extend(result.menu_hotspots);
            self.drag_metric_hotspots.extend(result.drag_hotspots);
            self.container_header_hotspots
                .extend(result.header_hotspots);
            if result.overlap_confirm {
                if let Some((target_x, target_y)) = overlap_targets.get(&index) {
                    self.overlap_confirms
                        .push((object.id.clone(), [*target_x, *target_y]));
                }
            }
        }
        process_cover_indices
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_process_covers(
        &mut self,
        ui: &mut egui::Ui,
        dynamic: &DynamicState,
        selected_objects: &[String],
        drag_visual: Option<(Vec2, &HashSet<String>)>,
        pointer_pos: Option<Pos2>,
        process_cover_indices: &[usize],
        is_overlap: &[bool],
        overlap_targets: &HashMap<usize, (i32, i32)>,
        highlighted_entries: &HashSet<u32>,
    ) {
        let painter = ui.painter();
        let clip_rect = ui.clip_rect();
        let cell_px = self.cell_px();
        let zoom = self.camera.zoom;

        for &index in process_cover_indices {
            let object = &self.objects[index];
            let mut screen_pos = self.cell_to_screen(object.rect.x, object.rect.y);
            if let Some((shift, ids)) = &drag_visual {
                if ids.contains(&object.id) {
                    screen_pos += *shift;
                }
            }
            let card_w = 512.0 * zoom;
            let card_h = super::object::process_total_height(object, dynamic, zoom, card_w);
            let rect_px = Rect::from_min_size(screen_pos, Vec2::new(card_w, card_h));
            if !rect_px.intersects(clip_rect) {
                continue;
            }
            let is_selected = selected_objects.iter().any(|id| id == &object.id);
            let result = super::object::paint_process(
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
                is_selected,
                is_overlap[index],
                overlap_targets.get(&index).copied(),
                highlighted_entries,
                self.selected_container
                    .as_ref()
                    .and_then(|(id, direction)| (id == &object.id).then_some(*direction)),
            );
            if result.overlap_confirm {
                if let Some((target_x, target_y)) = overlap_targets.get(&index) {
                    self.overlap_confirms
                        .push((object.id.clone(), [*target_x, *target_y]));
                }
            }
        }
    }
}

fn process_hidden_by_cover(
    canvas: &Canvas,
    object: &ObjectGeom,
    selected_objects: &[String],
    drag_visual: Option<(Vec2, &HashSet<String>)>,
    pointer_pos: Option<Pos2>,
) -> bool {
    let cell_px = canvas.cell_px();
    let mut parent_id = object.parent.clone();
    while let Some(id) = parent_id {
        let Some(parent) = canvas.objects.iter().find(|candidate| candidate.id == id) else {
            break;
        };
        if parent.kind == NodeKind::Department {
            let mut parent_pos = canvas.cell_to_screen(parent.rect.x, parent.rect.y);
            if let Some((shift, ids)) = &drag_visual {
                if ids.contains(&parent.id) {
                    parent_pos += *shift;
                }
            }
            let parent_rect = Rect::from_min_size(
                parent_pos,
                Vec2::new(
                    parent.rect.w as f32 * cell_px,
                    parent.rect.h as f32 * cell_px,
                ),
            );
            let parent_hovered =
                pointer_pos.map_or(false, |position| parent_rect.contains(position));
            let parent_revealed = parent_hovered
                || department_is_revealed(&canvas.objects, &parent.id, selected_objects);
            if !parent_revealed {
                return true;
            }
        }
        parent_id = parent.parent.clone();
    }
    false
}

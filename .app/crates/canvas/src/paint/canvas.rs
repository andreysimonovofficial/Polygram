use std::collections::HashSet;

use egui::{Pos2, Vec2};
use polygram_core::DynamicState;

use crate::{Canvas, Direction, EntryGeom, ObjectGeom};

impl Canvas {
    /// Main render function: background, dot grid, department frames and process cards.
    /// `suppress_overlap` — подавить вычисление наложения (жёлтая пунктирная рамка);
    /// устанавливается в `true` во время перетаскивания (Drag), так как рамка и
    /// уведомление о наложении показываются только после сброса (Drop).
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        ui: &mut egui::Ui,
        dynamic: &DynamicState,
        _hovered_object: Option<&str>,
        selected_objects: &[String],
        drag_visual: Option<(Vec2, &HashSet<String>)>,
        suppress_overlap: bool,
        overlap_notifications: &[(String, i32, i32)],
        drag_visual_object: Option<(&ObjectGeom, Pos2)>,
        drag_visual_metric: Option<(&str, Direction, &str, f32, Pos2)>,
        drag_visual_container: Option<(&str, Direction, Vec<EntryGeom>, f32, f32, Pos2)>,
    ) {
        let clip_rect = ui.clip_rect();
        let pointer_pos = ui.ctx().input(|input| input.pointer.hover_pos());

        self.add_metric_hotspots.clear();
        self.container_menu_hotspots.clear();
        self.container_header_hotspots.clear();
        self.drag_metric_hotspots.clear();
        self.overlap_confirms.clear();

        let highlighted_entries = super::highlight::highlighted_entries(
            &self.objects,
            &self.edges,
            self.highlighted_metric.as_ref(),
        );
        super::background::paint_background(
            ui.painter(),
            clip_rect,
            &self.theme,
            &self.camera,
            self.cell_size,
            &mut self.dot_grid,
        );
        self.paint_department_frames(ui, dynamic, selected_objects, drag_visual, pointer_pos);

        let is_overlap = super::overlap::overlap_flags(
            &self.objects,
            dynamic,
            &self.camera,
            self.cell_size,
            drag_visual,
            suppress_overlap,
        );
        let overlap_targets = super::overlap::overlap_targets(&self.objects, overlap_notifications);
        let process_cover_indices = self.paint_process_cards(
            ui,
            dynamic,
            selected_objects,
            drag_visual,
            pointer_pos,
            &is_overlap,
            &overlap_targets,
            &highlighted_entries,
        );

        // Связи рисуются после тел карточек и показателей, но до обложек.
        super::edge::paint_edges(
            ui.painter(),
            clip_rect,
            &self.objects,
            &self.edges,
            &mut self.edge_layer,
            dynamic,
            &self.theme,
            &self.camera,
            self.cell_size,
            drag_visual,
            &highlighted_entries,
        );
        self.paint_process_covers(
            ui,
            dynamic,
            selected_objects,
            drag_visual,
            pointer_pos,
            &process_cover_indices,
            &is_overlap,
            &overlap_targets,
            &highlighted_entries,
        );
        self.paint_department_covers(ui, dynamic, selected_objects, drag_visual, pointer_pos);
        self.paint_drag_previews(
            ui,
            dynamic,
            pointer_pos,
            drag_visual_object,
            drag_visual_metric,
            drag_visual_container,
        );
    }
}

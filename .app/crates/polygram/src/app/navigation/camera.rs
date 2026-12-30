//! Плавный переход камеры к узлу.

use super::*;

/// Параметры одного активного перехода камеры.
pub(super) struct CameraTransition {
    pub(super) target_object: String,
    pub(super) target_rect: polygram_core::Rect,
    pub(super) target_request_count: usize,
    pub(super) target_result_count: usize,
    pub(super) focus_direction: Option<Direction>,
    pub(super) focus_entry_id: Option<String>,
    pub(super) direction: Option<NavigationDirection>,
    pub(super) start_offset: Vec2,
    pub(super) target_offset: Vec2,
    pub(super) start_zoom: f32,
    pub(super) target_zoom: f32,
    pub(super) started_at: f64,
    pub(super) viewport: Rect,
    pub(super) frozen_counts: OffscreenCounts,
}

impl CameraTransition {
    /// Зафиксировать цель и её геометрию на момент начала перехода.
    pub(super) fn new(
        target: &ObjectGeom,
        direction: Option<NavigationDirection>,
        start_offset: Vec2,
        target_offset: Vec2,
        start_zoom: f32,
        target_zoom: f32,
        started_at: f64,
        viewport: Rect,
        frozen_counts: OffscreenCounts,
        focus: Option<&FocusRequest>,
    ) -> Self {
        Self {
            target_object: target.id.clone(),
            target_rect: target.rect,
            target_request_count: target.requests.len(),
            target_result_count: target.results.len(),
            focus_direction: focus.and_then(|request| request.direction),
            focus_entry_id: focus.and_then(|request| request.entry_id.clone()),
            direction,
            start_offset,
            target_offset,
            start_zoom,
            target_zoom,
            started_at,
            viewport,
            frozen_counts,
        }
    }
}

impl PolygramApp {
    /// Обновить плавный переход камеры и отменить его при ручном управлении
    /// или изменении геометрии цели. Действие пользователя имеет приоритет.
    pub(crate) fn update_camera_navigation(
        &mut self,
        ctx: &Context,
        canvas_response: &Response,
        viewport: Rect,
    ) {
        let manual_camera_input = canvas_response.hovered()
            && (canvas_response.dragged_by(PointerButton::Secondary)
                || canvas_response.dragged_by(PointerButton::Middle)
                || ctx.input(|input| input.smooth_scroll_delta().y.abs() > 0.001));
        if manual_camera_input {
            self.camera_navigation.cancel();
        }

        if self.camera_navigation.pending_focus.is_some() {
            let dynamic = self.engine.dynamic_state();
            self.begin_agent_focus(ctx, &dynamic, viewport);
        }

        let Some(transition) = self.camera_navigation.transition.as_ref() else {
            return;
        };
        let viewport_changed = transition.viewport != viewport;
        let geometry_current = target_geometry_is_current(&self.canvas.objects, transition);
        if viewport_changed || !geometry_current {
            // Агент может сразу добавить показатель к новому Процессу и изменить
            // его высоту. Центрирование тогда пересчитывается, а не теряется.
            let retry_focus = (!viewport_changed && transition.direction.is_none())
                .then(|| FocusRequest {
                    object_id: transition.target_object.clone(),
                    direction: transition.focus_direction,
                    entry_id: transition.focus_entry_id.clone(),
                })
                .filter(|request| {
                    self.canvas
                        .objects
                        .iter()
                        .any(|object| object.id == request.object_id)
                });
            if let Some(request) = retry_focus {
                self.camera_navigation.focus_detail(request);
            } else {
                self.camera_navigation.cancel();
            }
            ctx.request_repaint();
            return;
        }

        let now = ctx.input(|input| input.time);
        let progress =
            ((now - transition.started_at) / TRANSITION_DURATION_SECONDS).clamp(0.0, 1.0) as f32;
        let eased = progress * progress * (3.0 - 2.0 * progress);
        let start_offset = transition.start_offset;
        let target_offset = transition.target_offset;
        let start_zoom = transition.start_zoom;
        let target_zoom = transition.target_zoom;
        self.canvas.camera.offset = start_offset + (target_offset - start_offset) * eased;
        self.canvas.camera.zoom = start_zoom + (target_zoom - start_zoom) * eased;
        if progress >= 1.0 {
            self.canvas.camera.offset = target_offset;
            self.canvas.camera.zoom = target_zoom;
            self.camera_navigation.finish();
        }
        // Перерисовка требуется только на коротком интервале активного перехода.
        ctx.request_repaint();
    }

    /// Начать центрирование цели, запрошенной через живой MCP-контур.
    pub(super) fn begin_agent_focus(
        &mut self,
        ctx: &Context,
        dynamic: &DynamicState,
        viewport: Rect,
    ) {
        let Some(request) = self.camera_navigation.pending_focus.take() else {
            return;
        };
        let Some(target) = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == request.object_id)
            .cloned()
        else {
            return;
        };
        let Some((target_zoom, target_offset)) = geometry::focused_target_offset(
            &self.canvas,
            dynamic,
            &target,
            viewport,
            request.direction,
            request.entry_id.as_deref(),
        ) else {
            return;
        };
        let frozen_counts =
            geometry::count_offscreen(&self.canvas, dynamic, self.canvas.camera.offset, viewport);
        let now = ctx.input(|input| input.time);
        self.camera_navigation.avoid_object = Some(target.id.clone());
        self.camera_navigation.transition = Some(CameraTransition::new(
            &target,
            None,
            self.canvas.camera.offset,
            target_offset,
            self.canvas.camera.zoom,
            target_zoom,
            now,
            viewport,
            frozen_counts,
            Some(&request),
        ));
        self.log_event(
            LogCategory::Ui,
            "object_focus",
            Some(&target.id),
            format!("Центрирование объекта {}", target.id),
            None,
            None,
            true,
        );
        ctx.request_repaint();
    }

    /// Выбрать ближайший объект и начать новый переход от текущего положения камеры.
    pub(super) fn begin_camera_navigation(
        &mut self,
        ui: &egui::Ui,
        dynamic: &DynamicState,
        viewport: Rect,
        direction: NavigationDirection,
        displayed_counts: OffscreenCounts,
    ) {
        self.camera_navigation.pending_focus = None;
        let repeated_same_direction = self
            .camera_navigation
            .transition
            .as_ref()
            .is_some_and(|transition| transition.direction == Some(direction));
        if !repeated_same_direction {
            self.camera_navigation.visited_objects.clear();
        }
        let excluded_objects = if repeated_same_direction {
            self.camera_navigation.visited_objects.as_slice()
        } else {
            &[]
        };
        let Some((target_object, target_offset)) =
            geometry::nearest_object(&self.canvas, dynamic, viewport, direction, excluded_objects)
        else {
            self.camera_navigation.cancel();
            ui.ctx().request_repaint();
            return;
        };
        let Some(target) = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == target_object)
            .cloned()
        else {
            self.camera_navigation.cancel();
            ui.ctx().request_repaint();
            return;
        };
        let now = ui.ctx().input(|input| input.time);
        self.select_centered_object(target.id.clone());
        self.camera_navigation.visited_objects.push(target_object);
        self.camera_navigation.avoid_object = Some(target.id.clone());
        self.camera_navigation.transition = Some(CameraTransition::new(
            &target,
            Some(direction),
            self.canvas.camera.offset,
            target_offset,
            self.canvas.camera.zoom,
            self.canvas.camera.zoom,
            now,
            viewport,
            displayed_counts,
            None,
        ));
        self.log_event(
            LogCategory::Ui,
            "offscreen_navigation",
            Some(&target.id),
            format!(
                "{}: переход к ближайшему объекту {}",
                direction.title(),
                target.id
            ),
            None,
            None,
            true,
        );
        ui.ctx().request_repaint();
    }
}

/// Проверить, что цель не удалена и её влияющая на отображение геометрия не изменилась.
pub(super) fn target_geometry_is_current(
    objects: &[ObjectGeom],
    transition: &CameraTransition,
) -> bool {
    objects
        .iter()
        .find(|object| object.id == transition.target_object)
        .is_some_and(|object| {
            object.rect == transition.target_rect
                && object.requests.len() == transition.target_request_count
                && object.results.len() == transition.target_result_count
        })
}

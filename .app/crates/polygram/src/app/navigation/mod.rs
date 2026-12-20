//! Навигация к объектам за пределами видимой области и фокус выбранных объектов.
//! Подсчитывает объекты по сторонам, выбирает ближайший и управляет
//! коротким перемещением камеры с подходящим масштабом и стандартным выделением цели.

mod button;
mod geometry;

use egui::{Context, FontId, PointerButton, Rect, Response, RichText, Vec2};
use polygram_core::{Direction, DynamicState, ObjectGeom};

use crate::app::log::LogCategory;
use crate::app::PolygramApp;
use button::BUTTON_OBJECT_GAP;

/// Отступ объекта от края после перехода.
const OBJECT_EDGE_MARGIN: f32 = 24.0;
/// Продолжительность плавного перехода в секундах.
const TRANSITION_DURATION_SECONDS: f64 = 0.25;

/// Направление перехода к объектам за видимой областью.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavigationDirection {
    Left,
    Right,
    Up,
    Down,
}

impl NavigationDirection {
    /// Все направления в порядке отрисовки кнопок.
    const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Up, Self::Down];

    /// Название направления для кнопки и журнала событий.
    fn title(self) -> &'static str {
        match self {
            Self::Left => "Слева",
            Self::Right => "Справа",
            Self::Up => "Вверху",
            Self::Down => "Внизу",
        }
    }
}

/// Количество полностью невидимых объектов по каждой стороне.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct OffscreenCounts {
    left: usize,
    right: usize,
    up: usize,
    down: usize,
}

impl OffscreenCounts {
    /// Получить количество для выбранного направления.
    fn get(self, direction: NavigationDirection) -> usize {
        match direction {
            NavigationDirection::Left => self.left,
            NavigationDirection::Right => self.right,
            NavigationDirection::Up => self.up,
            NavigationDirection::Down => self.down,
        }
    }

    /// Увеличить количество для выбранного направления.
    fn increment(&mut self, direction: NavigationDirection) {
        match direction {
            NavigationDirection::Left => self.left += 1,
            NavigationDirection::Right => self.right += 1,
            NavigationDirection::Up => self.up += 1,
            NavigationDirection::Down => self.down += 1,
        }
    }
}

/// Точный объект экскурсии или обычного центрирования.
#[derive(Clone, Debug)]
struct FocusRequest {
    object_id: String,
    direction: Option<Direction>,
    entry_id: Option<String>,
}

impl FocusRequest {
    fn object(object_id: String) -> Self {
        Self {
            object_id,
            direction: None,
            entry_id: None,
        }
    }
}

/// Состояние автоматического перемещения камеры к объекту.
#[derive(Default)]
pub(super) struct CameraNavigation {
    transition: Option<CameraTransition>,
    /// Объект и необязательная строка, ожидающие центрирования в следующем кадре.
    pending_focus: Option<FocusRequest>,
    /// Цели, уже выбранные серией быстрых повторных нажатий в одном направлении.
    visited_objects: Vec<String>,
    /// Объект, которого кнопки не должны перекрывать после перехода.
    avoid_object: Option<String>,
}

impl CameraNavigation {
    /// Запросить центрирование объекта в следующем кадре.
    /// Повторный запрос заменяет прежний, поэтому серия завершается на последней цели.
    pub(super) fn focus_object(&mut self, object_id: String) {
        self.focus_detail(FocusRequest::object(object_id));
    }

    /// Запросить центрирование Контейнера или конкретного Показателя.
    fn focus_detail(&mut self, request: FocusRequest) {
        self.pending_focus = Some(request);
        self.visited_objects.clear();
    }

    /// Тестовый признак того, что команда поставила объект в очередь центрирования.
    #[cfg(test)]
    pub(super) fn pending_focus_id(&self) -> Option<&str> {
        self.pending_focus
            .as_ref()
            .map(|request| request.object_id.as_str())
    }

    /// Отменить переход и очистить связанное с ним состояние.
    fn cancel(&mut self) {
        self.transition = None;
        self.pending_focus = None;
        self.visited_objects.clear();
        self.avoid_object = None;
    }

    /// Завершить переход, сохранив защиту достигнутого объекта от перекрытия.
    fn finish(&mut self) {
        self.transition = None;
        self.visited_objects.clear();
    }
}

/// Параметры одного активного перехода камеры.
struct CameraTransition {
    target_object: String,
    target_rect: polygram_core::Rect,
    target_request_count: usize,
    target_result_count: usize,
    focus_direction: Option<Direction>,
    focus_entry_id: Option<String>,
    direction: Option<NavigationDirection>,
    start_offset: Vec2,
    target_offset: Vec2,
    start_zoom: f32,
    target_zoom: f32,
    started_at: f64,
    viewport: Rect,
    frozen_counts: OffscreenCounts,
}

impl CameraTransition {
    /// Зафиксировать цель и её геометрию на момент начала перехода.
    fn new(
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
    /// Применить стандартное одиночное выделение к объекту, на который наводится камера.
    fn select_centered_object(&mut self, object_id: String) {
        self.toggle_select(object_id, false);
        self.highlighted_metric = None;
        self.selected_container = None;
    }

    /// Выделить объект и плавно центрировать камеру с масштабом, подходящим его типу.
    /// Единая точка для выбора в Sidebar, создания агентом, поиска и экскурсии.
    pub(crate) fn focus_object(&mut self, object_id: String) {
        self.select_centered_object(object_id.clone());
        self.camera_navigation.focus_object(object_id);
    }

    /// Выделить Контейнер и центрировать камеру на его содержимом.
    pub(crate) fn focus_container(&mut self, object_id: String, direction: Direction) {
        self.select_centered_object(object_id.clone());
        self.selected_container = Some((object_id.clone(), direction));
        self.camera_navigation.focus_detail(FocusRequest {
            object_id,
            direction: Some(direction),
            entry_id: None,
        });
    }

    /// Выделить конкретный Показатель и центрировать камеру на его строке.
    pub(crate) fn focus_metric(
        &mut self,
        object_id: String,
        direction: Direction,
        entry_id: String,
    ) {
        self.select_centered_object(object_id.clone());
        self.highlighted_metric = Some((object_id.clone(), direction, entry_id.clone()));
        self.camera_navigation.focus_detail(FocusRequest {
            object_id,
            direction: Some(direction),
            entry_id: Some(entry_id),
        });
    }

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

    /// Нарисовать кнопки по сторонам холста и обработать переходы.
    /// Возвращает `true`, если указатель находится над одной из кнопок,
    /// чтобы холст не обрабатывал это нажатие как выделение или начало драга.
    pub(crate) fn render_navigation_buttons(
        &mut self,
        ui: &mut egui::Ui,
        dynamic: &DynamicState,
    ) -> bool {
        let viewport = ui.clip_rect();
        let displayed_counts = match self.camera_navigation.transition.as_ref() {
            Some(transition) => transition.frozen_counts,
            None => geometry::count_offscreen(
                &self.canvas,
                dynamic,
                self.canvas.camera.offset,
                viewport,
            ),
        };
        let theme = self.canvas.theme;
        let mut obstacles = Vec::new();
        if let Some(target_rect) = self
            .camera_navigation
            .avoid_object
            .as_deref()
            .and_then(|object_id| {
                self.canvas
                    .objects
                    .iter()
                    .find(|object| object.id == object_id)
                    .and_then(|object| {
                        geometry::object_screen_rect(
                            &self.canvas,
                            dynamic,
                            object,
                            self.canvas.camera.offset,
                        )
                    })
            })
            .filter(|rect| rects_have_positive_overlap(*rect, viewport))
        {
            obstacles.push(target_rect.expand(BUTTON_OBJECT_GAP));
        }

        let mut pointer_over_button = false;
        for direction in NavigationDirection::ALL {
            let count = displayed_counts.get(direction);
            if count == 0 {
                continue;
            }
            let label = navigation_label(direction, count);
            let Some(button_rect) =
                button::navigation_button_rect(ui, viewport, direction, count, &obstacles)
            else {
                continue;
            };
            obstacles.push(button_rect.expand(BUTTON_OBJECT_GAP));
            let button = egui::Button::new(
                RichText::new(label)
                    .font(FontId::proportional(14.0))
                    .color(theme.text),
            )
            .fill(theme.menu_item_bg_fill)
            .stroke(egui::Stroke::new(
                theme.menu_frame_stroke_width.max(1.0),
                theme.menu_frame_stroke_color,
            ))
            .corner_radius(theme.menu_item_rounding);
            let response = ui.put(button_rect, button);
            pointer_over_button |= response.hovered();
            if response.clicked() {
                self.begin_camera_navigation(ui, dynamic, viewport, direction, displayed_counts);
            }
        }

        pointer_over_button
    }

    /// Начать центрирование цели, запрошенной через живой MCP-контур.
    fn begin_agent_focus(&mut self, ctx: &Context, dynamic: &DynamicState, viewport: Rect) {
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
    fn begin_camera_navigation(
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
fn target_geometry_is_current(objects: &[ObjectGeom], transition: &CameraTransition) -> bool {
    objects
        .iter()
        .find(|object| object.id == transition.target_object)
        .is_some_and(|object| {
            object.rect == transition.target_rect
                && object.requests.len() == transition.target_request_count
                && object.results.len() == transition.target_result_count
        })
}

/// Проверить пересечение прямоугольников с ненулевой площадью.
fn rects_have_positive_overlap(left: Rect, right: Rect) -> bool {
    left.min.x < right.max.x
        && left.max.x > right.min.x
        && left.min.y < right.max.y
        && left.max.y > right.min.y
}

/// Сформировать подпись кнопки с грамматически корректным числом объектов.
fn navigation_label(direction: NavigationDirection, count: usize) -> String {
    format!("{}: {} {}", direction.title(), count, object_word(count))
}

/// Получить форму слова «объект» для русского числительного.
fn object_word(count: usize) -> &'static str {
    let last_two = count % 100;
    let last = count % 10;
    if (11..=14).contains(&last_two) {
        "объектов"
    } else {
        match last {
            1 => "объект",
            2..=4 => "объекта",
            _ => "объектов",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_canvas::Canvas;

    #[test]
    fn russian_object_word_has_correct_forms() {
        let cases = [
            (0, "объектов"),
            (1, "объект"),
            (2, "объекта"),
            (4, "объекта"),
            (5, "объектов"),
            (11, "объектов"),
            (14, "объектов"),
            (21, "объект"),
            (22, "объекта"),
            (25, "объектов"),
            (101, "объект"),
            (111, "объектов"),
        ];
        for (count, expected) in cases {
            assert_eq!(object_word(count), expected, "count: {count}");
        }
    }

    #[test]
    fn label_contains_direction_count_and_word() {
        assert_eq!(
            navigation_label(NavigationDirection::Right, 3),
            "Справа: 3 объекта"
        );
        assert_eq!(
            navigation_label(NavigationDirection::Up, 1),
            "Вверху: 1 объект"
        );
    }

    #[test]
    fn latest_focus_request_wins_and_manual_cancel_clears_it() {
        let mut navigation = CameraNavigation::default();
        navigation.focus_object("first".to_owned());
        navigation.focus_object("last".to_owned());
        assert_eq!(navigation.pending_focus_id(), Some("last"));
        navigation.cancel();
        assert_eq!(navigation.pending_focus_id(), None);
    }

    #[test]
    fn target_geometry_change_invalidates_transition() {
        let mut canvas = Canvas::new();
        let id = canvas.add_department(70, 10, "target");
        let target = canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .clone();
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1000.0, 800.0));
        let transition = CameraTransition::new(
            &target,
            Some(NavigationDirection::Right),
            Vec2::ZERO,
            Vec2::new(-300.0, 160.0),
            1.0,
            1.0,
            0.0,
            viewport,
            OffscreenCounts::default(),
            None,
        );
        assert!(target_geometry_is_current(&canvas.objects, &transition));

        canvas.objects[0].rect.x += 1;
        assert!(!target_geometry_is_current(&canvas.objects, &transition));
    }
}

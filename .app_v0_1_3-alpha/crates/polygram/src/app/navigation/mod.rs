//! Кнопки перехода к объектам за пределами видимой области холста.
//! Подсчитывает объекты по сторонам, выбирает ближайший и управляет
//! коротким перемещением камеры без изменения масштаба и выделения.

mod geometry;

use egui::{Color32, Context, FontId, PointerButton, Pos2, Rect, Response, RichText, Vec2};
use polygram_core::DynamicState;

use crate::app::log::LogCategory;
use crate::app::PolygramApp;

/// Отступ кнопки от края видимой области холста.
const BUTTON_EDGE_MARGIN: f32 = 12.0;
/// Высота кнопки навигации.
const BUTTON_HEIGHT: f32 = 32.0;
/// Отступ объекта от края после перехода.
const OBJECT_EDGE_MARGIN: f32 = 24.0;
/// Минимальный зазор между объектом и остающейся кнопкой.
const BUTTON_OBJECT_GAP: f32 = 8.0;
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

/// Состояние автоматического перемещения камеры к объекту.
#[derive(Default)]
pub(super) struct CameraNavigation {
    transition: Option<CameraTransition>,
}

/// Параметры одного активного перехода камеры.
struct CameraTransition {
    target_object: String,
    start_offset: Vec2,
    target_offset: Vec2,
    started_at: f64,
    viewport: Rect,
    frozen_counts: OffscreenCounts,
}

impl PolygramApp {
    /// Обновить плавный переход камеры и отменить его при ручном управлении.
    /// Вызывается до обычной обработки камеры, чтобы действие пользователя
    /// в том же кадре имело приоритет над автоматическим перемещением.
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
            self.camera_navigation.transition = None;
        }

        let Some(transition) = self.camera_navigation.transition.as_ref() else {
            return;
        };
        if transition.viewport != viewport
            || !self
                .canvas
                .objects
                .iter()
                .any(|object| object.id == transition.target_object)
        {
            self.camera_navigation.transition = None;
            ctx.request_repaint();
            return;
        }

        let now = ctx.input(|input| input.time);
        let progress =
            ((now - transition.started_at) / TRANSITION_DURATION_SECONDS).clamp(0.0, 1.0) as f32;
        let eased = progress * progress * (3.0 - 2.0 * progress);
        let start_offset = transition.start_offset;
        let target_offset = transition.target_offset;
        self.canvas.camera.offset = start_offset + (target_offset - start_offset) * eased;
        if progress >= 1.0 {
            self.canvas.camera.offset = target_offset;
            self.camera_navigation.transition = None;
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
        let current_counts =
            geometry::count_offscreen(&self.canvas, dynamic, self.canvas.camera.offset, viewport);
        let displayed_counts = self
            .camera_navigation
            .transition
            .as_ref()
            .map_or(current_counts, |transition| transition.frozen_counts);
        let theme = self.canvas.theme;
        let mut pointer_over_button = false;

        for direction in NavigationDirection::ALL {
            let count = displayed_counts.get(direction);
            if count == 0 {
                continue;
            }
            let label = navigation_label(direction, count);
            let button_rect = navigation_button_rect(ui, viewport, direction, count);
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

    /// Выбрать ближайший объект и начать новый переход от текущего положения камеры.
    fn begin_camera_navigation(
        &mut self,
        ui: &egui::Ui,
        dynamic: &DynamicState,
        viewport: Rect,
        direction: NavigationDirection,
        displayed_counts: OffscreenCounts,
    ) {
        let Some((target_object, base_offset)) =
            geometry::nearest_object(&self.canvas, dynamic, viewport, direction)
        else {
            self.camera_navigation.transition = None;
            ui.ctx().request_repaint();
            return;
        };
        let target_offset = self.target_offset_with_button_clearance(
            ui,
            dynamic,
            viewport,
            direction,
            &target_object,
            base_offset,
        );
        let now = ui.ctx().input(|input| input.time);
        self.camera_navigation.transition = Some(CameraTransition {
            target_object: target_object.clone(),
            start_offset: self.canvas.camera.offset,
            target_offset,
            started_at: now,
            viewport,
            frozen_counts: displayed_counts,
        });
        self.log_event(
            LogCategory::Ui,
            "offscreen_navigation",
            Some(&target_object),
            format!(
                "{}: переход к ближайшему объекту {}",
                direction.title(),
                target_object
            ),
            None,
            None,
            true,
        );
        ui.ctx().request_repaint();
    }

    /// Учесть кнопку, которая останется после перехода, и освободить место для объекта.
    fn target_offset_with_button_clearance(
        &self,
        ui: &egui::Ui,
        dynamic: &DynamicState,
        viewport: Rect,
        direction: NavigationDirection,
        target_object: &str,
        base_offset: Vec2,
    ) -> Vec2 {
        let target_counts = geometry::count_offscreen(&self.canvas, dynamic, base_offset, viewport);
        let remaining = target_counts.get(direction);
        if remaining == 0 {
            return base_offset;
        }
        let button_rect = navigation_button_rect(ui, viewport, direction, remaining);
        geometry::offset_with_button_clearance(
            &self.canvas,
            dynamic,
            target_object,
            base_offset,
            viewport,
            direction,
            button_rect,
        )
    }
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

/// Вычислить прямоугольник кнопки по центру соответствующей стороны холста.
fn navigation_button_rect(
    ui: &egui::Ui,
    viewport: Rect,
    direction: NavigationDirection,
    count: usize,
) -> Rect {
    let text_size = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(
                navigation_label(direction, count),
                FontId::proportional(14.0),
                Color32::WHITE,
            )
            .size()
    });
    let size = Vec2::new((text_size.x + 28.0).max(96.0), BUTTON_HEIGHT);
    let center = match direction {
        NavigationDirection::Left => Pos2::new(
            viewport.min.x + BUTTON_EDGE_MARGIN + size.x * 0.5,
            viewport.center().y,
        ),
        NavigationDirection::Right => Pos2::new(
            viewport.max.x - BUTTON_EDGE_MARGIN - size.x * 0.5,
            viewport.center().y,
        ),
        NavigationDirection::Up => Pos2::new(
            viewport.center().x,
            viewport.min.y + BUTTON_EDGE_MARGIN + size.y * 0.5,
        ),
        NavigationDirection::Down => Pos2::new(
            viewport.center().x,
            viewport.max.y - BUTTON_EDGE_MARGIN - size.y * 0.5,
        ),
    };
    Rect::from_center_size(center, size)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

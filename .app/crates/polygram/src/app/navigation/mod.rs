//! Навигация к объектам за пределами видимой области и фокус выбранных объектов.
//! Подсчитывает объекты по сторонам, выбирает ближайший и управляет
//! коротким перемещением камеры с подходящим масштабом и стандартным выделением цели.

mod button;
mod geometry;

use crate::app::controls;
use egui::{Context, PointerButton, Rect, Response, Vec2};
use polygram_core::{Direction, DynamicState, ObjectGeom};

use crate::app::log::LogCategory;
use crate::app::PolygramApp;
use button::BUTTON_OBJECT_GAP;

mod camera;
use camera::*;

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

    /// Выделить конкретный Показатель и центрировать его Процесс с читаемым масштабом.
    pub(crate) fn focus_metric(
        &mut self,
        object_id: String,
        direction: Direction,
        entry_id: String,
    ) {
        self.select_centered_object(object_id.clone());
        self.highlighted_metric = Some((object_id.clone(), direction, entry_id.clone()));
        self.camera_navigation.focus_object(object_id);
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
            let response = controls::place(ui, button_rect, &label);
            pointer_over_button |= response.hovered();
            if response.clicked() {
                self.begin_camera_navigation(ui, dynamic, viewport, direction, displayed_counts);
            }
        }

        pointer_over_button
    }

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

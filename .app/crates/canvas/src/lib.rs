//! Canvas Polygram: состояние холста и координатные преобразования.
//! Отрисовка, камера, hit-testing, шрифты и маршрутизация разделены по модулям.

mod camera;
mod camera_input;
mod coordinates;
mod fonts;
mod hit_test;
mod icons;
pub mod modal;
mod object_factory;
mod object_rect;
pub mod paint;
mod paint_department;
mod parent_width;
pub mod routing;
mod selection;
pub mod theme;

#[cfg(test)]
mod tests;

pub use camera::Camera;
pub use fonts::{
    register_inter_fonts, INTER_BOLD, INTER_MEDIUM, INTER_REGULAR, INTER_SEMIBOLD,
    JETBRAINS_MONO_MEDIUM, JETBRAINS_MONO_REGULAR,
};
pub use icons::{default_icon_for, lucide_by_name, paint_lucide};
pub use object_rect::ObjectRect;
pub use paint::{paint_add_row, paint_process, ProcessPaintResult};
pub use paint_department::paint_department_frame;
pub use polygram_core::geometry::{EdgeGeom, EntryGeom, ObjectGeom};
pub use polygram_core::types::{Direction, NodeKind, StatusCode};
pub use theme::{status_dot_color, status_label_ru, Theme};

use egui::{Pos2, Rect};

/// Canvas Polygram.
pub struct Canvas {
    /// Theme of the canvas (colors and geometry).
    pub theme: Theme,
    /// Camera of the canvas (offset and zoom).
    pub camera: Camera,
    /// Size of one grid cell in world coordinates.
    pub cell_size: f32,
    /// Objects on the canvas (processes and departments).
    pub objects: Vec<ObjectGeom>,
    /// Связи между показателями (ключи записей). Линии строятся из них и положения карточек.
    pub edges: Vec<EdgeGeom>,
    /// Кэш маршрутов линий связи (не сериализуется).
    edge_layer: routing::EdgeLayer,
    dot_grid: paint::DotGrid,
    /// Подсвеченный показатель: (id объекта, направление, имя показателя).
    pub highlighted_metric: Option<(String, Direction, String)>,
    /// Выделенный контейнер: (id родительского процесса, направление).
    pub selected_container: Option<(String, Direction)>,
    /// Горячие зоны добавления показателя (id объекта, направление, экранный rect).
    pub add_metric_hotspots: Vec<(String, Direction, Rect)>,
    /// Горячие зоны кнопки меню контейнера (id объекта, направление, экранный rect кнопки ≡).
    pub container_menu_hotspots: Vec<(String, Direction, Rect)>,
    /// Горячие зоны заголовка контейнера (id объекта, направление, экранный rect шапки).
    pub container_header_hotspots: Vec<(String, Direction, Rect)>,
    /// Горячие зоны строк показателей для перетаскивания.
    pub drag_metric_hotspots: Vec<(String, Direction, String, Rect)>,
    /// Подтверждения нажатия «Да» в уведомлении о наложении.
    pub overlap_confirms: Vec<(String, [i32; 2])>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

impl Canvas {
    /// Creates a new canvas with the dark theme, default camera, and 16.0 cell size.
    pub fn new() -> Self {
        Self {
            theme: Theme::dark(),
            camera: Camera::new(),
            cell_size: 16.0,
            objects: Vec::new(),
            edges: Vec::new(),
            edge_layer: routing::EdgeLayer::new(),
            dot_grid: Default::default(),
            add_metric_hotspots: Vec::new(),
            highlighted_metric: None,
            selected_container: None,
            container_menu_hotspots: Vec::new(),
            container_header_hotspots: Vec::new(),
            drag_metric_hotspots: Vec::new(),
            overlap_confirms: Vec::new(),
        }
    }

    /// Старое построение линий связи: линии не обходят друг друга.
    pub fn set_old_lines(&mut self, old: bool) {
        self.edge_layer.set_old_paths(old);
    }

    pub fn old_lines(&self) -> bool {
        self.edge_layer.old_paths()
    }

    /// Цвет фона карты под сеткой точек; `None` возвращает цвет темы.
    pub fn set_background(&mut self, color: Option<[u8; 3]>) {
        self.theme.bg = color.map_or(Theme::dark().bg, |[r, g, b]| {
            egui::Color32::from_rgb(r, g, b)
        });
    }

    /// Выбранный цвет фона, если он отличается от цвета темы.
    pub fn background(&self) -> Option<[u8; 3]> {
        let color = self.theme.bg;
        (color != Theme::dark().bg).then(|| [color.r(), color.g(), color.b()])
    }

    /// Returns the size of one cell in pixels, accounting for zoom.
    pub fn cell_px(&self) -> f32 {
        self.cell_size * self.camera.zoom
    }

    /// Converts a screen position to grid cell coordinates, snapped to integers.
    pub fn screen_to_cell(&self, screen_pos: Pos2) -> (i32, i32) {
        let zoom = self.camera.zoom;
        let offset = self.camera.offset;
        let cx = ((screen_pos.x / zoom - offset.x) / self.cell_size).round() as i32;
        let cy = ((screen_pos.y / zoom - offset.y) / self.cell_size).round() as i32;
        (cx, cy)
    }

    /// Converts a world position (grid cells) to screen pixels.
    pub fn cell_to_screen(&self, cell_x: i32, cell_y: i32) -> Pos2 {
        coordinates::cell_to_screen(&self.camera, self.cell_size, cell_x, cell_y)
    }
}

//! Canvas Polygram: background, dot grid, and objects (processes and departments).
//! Uses polygram_core::ObjectGeom for object geometry with request/result containers.
//!
//! Декомпозирован по модулям (один файл — одна ответственность):
//! - `camera`      — камера холста (смещение, зум)
//! - `object_rect` — прямоугольник объекта в координатах сетки
//! - `hit_test`    — определение объекта/шапки/отдела под экранной позицией
//! - `icons`       — иконки Lucide
//! - `paint`       — рендер объектов и линий связи
//! - `paint_department` — рендер frames отделов
//! - `theme`       — тема оформления
//! - `modal`       — универсальная оболочка модальных окон
//! - `routing`     — маршрутизация линий связи

mod camera;
mod hit_test;
mod icons;
pub mod modal;
mod object_rect;
pub mod paint;
mod paint_department;
pub mod routing;
mod selection;
pub mod theme;

pub use camera::Camera;
pub use icons::{default_icon_for, lucide_by_name, paint_lucide};
pub use object_rect::ObjectRect;
pub use paint::{paint_add_row, paint_process, ProcessPaintResult};
pub use paint_department::paint_department_frame;
pub use polygram_core::geometry::{EdgeGeom, EntryGeom, ObjectGeom};
pub use polygram_core::types::{Direction, NodeKind, StatusCode};
pub use theme::{status_dot_color, status_label_ru, Theme};

use std::collections::HashSet;

/// Встроенные данные шрифта Inter Regular (400).
pub const INTER_REGULAR: &'static [u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
/// Встроенные данные шрифта Inter Medium (500).
pub const INTER_MEDIUM: &'static [u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
/// Встроенные данные шрифта Inter SemiBold (600).
pub const INTER_SEMIBOLD: &'static [u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
/// Встроенные данные шрифта Inter Bold (700).
pub const INTER_BOLD: &'static [u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");
/// Встроенные данные шрифта JetBrains Mono Regular (400).
pub const JETBRAINS_MONO_REGULAR: &'static [u8] =
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
/// Встроенные данные шрифта JetBrains Mono Medium (500).
pub const JETBRAINS_MONO_MEDIUM: &'static [u8] =
    include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf");

/// Регистрирует начертания Inter и JetBrains Mono в контексте egui.
/// Вызывать один раз при инициализации приложения.
pub fn register_inter_fonts(ctx: &egui::Context) {
    use std::sync::Arc;
    let mut font_defs = egui::FontDefinitions::default();
    font_defs.font_data.insert(
        "inter_regular".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_REGULAR)),
    );
    font_defs.font_data.insert(
        "inter_medium".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_MEDIUM)),
    );
    font_defs.font_data.insert(
        "inter_semibold".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_SEMIBOLD)),
    );
    font_defs.font_data.insert(
        "inter_bold".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_BOLD)),
    );
    font_defs.font_data.insert(
        "jetbrains_mono_regular".to_owned(),
        Arc::new(egui::FontData::from_static(JETBRAINS_MONO_REGULAR)),
    );
    font_defs.font_data.insert(
        "jetbrains_mono_medium".to_owned(),
        Arc::new(egui::FontData::from_static(JETBRAINS_MONO_MEDIUM)),
    );
    let proportional_fallbacks = font_defs
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    // Inter-Regular остаётся основным пропорциональным шрифтом, а стандартная
    // цепочка продолжает обслуживать символы, которых нет в Inter.
    if let Some(proportional) = font_defs.families.get_mut(&egui::FontFamily::Proportional) {
        proportional.insert(0, "inter_regular".to_owned());
    }

    // Именованные начертания используются холстом и окнами напрямую. Каждое
    // получает собственную family с Regular и стандартными шрифтами в fallback.
    for font_name in ["inter_medium", "inter_semibold", "inter_bold"] {
        let mut family_fonts = vec![font_name.to_owned(), "inter_regular".to_owned()];
        family_fonts.extend(proportional_fallbacks.iter().cloned());
        font_defs
            .families
            .insert(egui::FontFamily::Name(font_name.into()), family_fonts);
    }

    let monospace_fallbacks = font_defs
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    for font_name in ["jetbrains_mono_regular", "jetbrains_mono_medium"] {
        let mut family_fonts = vec![font_name.to_owned()];
        family_fonts.extend(monospace_fallbacks.iter().cloned());
        font_defs
            .families
            .insert(egui::FontFamily::Name(font_name.into()), family_fonts);
    }

    // Стандартная Monospace-family окон намеренно не изменяется.
    ctx.set_fonts(font_defs);
}

use egui::{
    Color32, Context, PointerButton, Pos2, Rect, Response, Vec2,
};
use polygram_core::{id_allocator::allocate_id, DynamicState};
use selection::department_is_revealed;
use paint::cover_geometry::department_cover_rect;

/// Вычислить экранную ширину непосредственного родительского отдела процесса.
fn parent_department_screen_width(
    object: &ObjectGeom,
    objects: &[ObjectGeom],
    cell_px: f32,
) -> Option<f32> {
    let parent_id = object.parent.as_deref()?;
    objects
        .iter()
        .find(|candidate| {
            candidate.kind == NodeKind::Department && candidate.id.as_str() == parent_id
        })
        .map(|parent| parent.rect.w as f32 * cell_px)
}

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
    /// Горячие зоны строк показателей для перетаскивания (id объекта, направление, имя показателя, экранный rect строки).
    pub drag_metric_hotspots: Vec<(String, Direction, String, Rect)>,
    /// Подтверждения нажатия «Да» в уведомлении о наложении (id объекта, целевая клетка).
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
            add_metric_hotspots: Vec::new(),
            highlighted_metric: None,
            selected_container: None,
            container_menu_hotspots: Vec::new(),
            container_header_hotspots: Vec::new(),
            drag_metric_hotspots: Vec::new(),
            overlap_confirms: Vec::new(),
        }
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
        let zoom = self.camera.zoom;
        let offset = self.camera.offset;
        Pos2::new(
            (cell_x as f32 * self.cell_size + offset.x) * zoom,
            (cell_y as f32 * self.cell_size + offset.y) * zoom,
        )
    }

    /// Обработка камеры холста: зум колёсиком мыши к курсору и
    /// панорамирование правой или средней кнопкой мыши.
    pub fn handle_camera(&mut self, ctx: &Context, canvas_response: &Response, ui: &egui::Ui) {
        if !canvas_response.hovered() {
            return;
        }

        let scroll = ctx.input(|i| i.smooth_scroll_delta());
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

        // Панорамирование камеры свободно (без привязки к сетке во время перетаскивания).
        if canvas_response.dragged_by(PointerButton::Secondary)
            || canvas_response.dragged_by(PointerButton::Middle)
        {
            let delta = ui.input(|i| i.pointer.delta());
            if delta.x != 0.0 || delta.y != 0.0 {
                self.camera.offset += delta;
                ctx.request_repaint();
            }
        }

        // При отпускании кнопки панорамирования камера стыкуется к ближайшим
        // координатам выравнивания сетки.
        if canvas_response.drag_stopped_by(PointerButton::Secondary)
            || canvas_response.drag_stopped_by(PointerButton::Middle)
        {
            self.camera.offset.x = (self.camera.offset.x / self.cell_size).round() * self.cell_size;
            self.camera.offset.y = (self.camera.offset.y / self.cell_size).round() * self.cell_size;
            ctx.request_repaint();
        }
    }

    /// Adds a department at the given grid cell position.
    pub fn add_department(&mut self, cell_x: i32, cell_y: i32, name: impl Into<String>) -> String {
        let existing_ids: Vec<String> = self.objects.iter().map(|o| o.id.clone()).collect();
        let id = allocate_id(&existing_ids);
        let name = name.into();
        let ix = self.objects.len() as u32;
        self.objects.push(ObjectGeom {
            ix,
            id: id.clone(),
            name,
            kind: NodeKind::Department,
            rect: polygram_core::layout::Rect::new(cell_x, cell_y, 30, 30),
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: None,
            icon: String::new(),
        });
        id
    }

    /// Adds a process at the given grid cell position.
    pub fn add_process(&mut self, cell_x: i32, cell_y: i32, name: impl Into<String>) -> String {
        let existing_ids: Vec<String> = self.objects.iter().map(|o| o.id.clone()).collect();
        let id = allocate_id(&existing_ids);
        let name = name.into();
        let ix = self.objects.len() as u32;
        self.objects.push(ObjectGeom {
            ix,
            id: id.clone(),
            name,
            kind: NodeKind::Process,
            rect: polygram_core::layout::Rect::new(cell_x, cell_y, 16, 16),
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: None,
            icon: String::new(),
        });
        id
    }

    /// Main render function: background, dot grid, department frames and process cards.
    /// `suppress_overlap` — подавить вычисление наложения (жёлтая пунктирная рамка);
    /// устанавливается в `true` во время перетаскивания (Drag), так как рамка и
    /// уведомление о наложении показываются только после сброса (Drop).
    pub fn paint(
        &mut self,
        ui: &mut egui::Ui,
        dynamic: &DynamicState,
        hovered_object: Option<&str>,
        selected_objects: &[String],
        drag_visual: Option<(egui::Vec2, &HashSet<String>)>,
        // Подавить вычисление наложения (жёлтой пунктирной рамки): true во время
        // перетаскивания (Drag); рамка и уведомление показываются только после Drop.
        suppress_overlap: bool,
        // Уведомления о наложении: (id объекта, target_x, target_y) для отрисовки
        // как визуального состояния карточки.
        overlap_notifications: &[(String, i32, i32)],
        // Визуальная копия целого объекта (процесс/отдел) под курсором.
        drag_visual_object: Option<(&ObjectGeom, Pos2)>,
        // Визуальная копия строки показателя под курсором: (id объекта, направление, имя, ширина строки, позиция).
        drag_visual_metric: Option<(&str, Direction, &str, f32, Pos2)>,
        // Визуальная копия контейнера показателей: (id объекта, направление, показатели, ширина, высота, позиция).
        drag_visual_container: Option<(&str, Direction, Vec<EntryGeom>, f32, f32, Pos2)>,
    ) {
        let painter = ui.painter();
        let clip_rect = ui.clip_rect();
        let cell_px = self.cell_px();
        let zoom = self.camera.zoom;
        let offset = self.camera.offset;
        let grid_color = self.theme.grid_color;
        let dot_radius_world = self.theme.dot_radius_world;

        let pointer_pos = ui.ctx().input(|i| i.pointer.hover_pos());

        self.add_metric_hotspots.clear();
        self.container_menu_hotspots.clear();
        self.container_header_hotspots.clear();
        self.drag_metric_hotspots.clear();
        self.overlap_confirms.clear();

        // Вычислить множество индексов записей показателей для подсветки:
        // сам нажатый показатель + все соседние через линии связи.
        let mut highlighted_entries: HashSet<u32> = HashSet::new();
        if let Some((ref obj_id, ref dir, ref name)) = self.highlighted_metric {
            let clicked_ix = self.objects.iter().find_map(|o| {
                if o.id != *obj_id {
                    return None;
                }
                let entries = match dir {
                    Direction::Request => &o.requests,
                    Direction::Result => &o.results,
                };
                entries.iter().find(|e| e.name == *name).map(|e| e.ix)
            });
            if let Some(ix) = clicked_ix {
                highlighted_entries.insert(ix);
                for e in &self.edges {
                    if e.from == ix {
                        highlighted_entries.insert(e.to);
                    } else if e.to == ix {
                        highlighted_entries.insert(e.from);
                    }
                }
            }
        }

        // Canvas background.
        painter.rect_filled(clip_rect, 0.0, self.theme.bg);

        // Dot grid with fade on zoom out.
        const FADE_ZOOM_MAX: f32 = 1.0;
        const FADE_ZOOM_MIN: f32 = 0.2;
        let alpha = ((zoom - FADE_ZOOM_MIN) / (FADE_ZOOM_MAX - FADE_ZOOM_MIN)).clamp(0.0, 1.0);
        if alpha > 0.0 {
            let color = Color32::from_rgba_unmultiplied(
                grid_color.r(),
                grid_color.g(),
                grid_color.b(),
                (255.0 * alpha) as u8,
            );
            let dot_radius_px = (dot_radius_world * cell_px).max(0.5);

            let min_cx = ((clip_rect.min.x / zoom - offset.x) / self.cell_size).floor() as i32;
            let max_cx = ((clip_rect.max.x / zoom - offset.x) / self.cell_size).ceil() as i32;
            let min_cy = ((clip_rect.min.y / zoom - offset.y) / self.cell_size).floor() as i32;
            let max_cy = ((clip_rect.max.y / zoom - offset.y) / self.cell_size).ceil() as i32;

            for c in min_cx..=max_cx {
                let sx = (c as f32 * self.cell_size + offset.x) * zoom;
                for r in min_cy..=max_cy {
                    let sy = (r as f32 * self.cell_size + offset.y) * zoom;
                    painter.circle_filled(Pos2::new(sx, sy), dot_radius_px, color);
                }
            }
        }

        // Department frames: hovered departments first (normal header/content, drawn behind children).
        for object in &self.objects {
            if object.kind != NodeKind::Department {
                continue;
            }
            let r = &object.rect;
            let mut screen_pos = self.cell_to_screen(r.x, r.y);
            if let Some((shift, ids)) = &drag_visual {
                if ids.contains(&object.id) {
                    screen_pos = screen_pos + *shift;
                }
            }
            let rect_px = Rect::from_min_size(
                screen_pos,
                Vec2::new(r.w as f32 * cell_px, r.h as f32 * cell_px),
            );
            if !rect_px.intersects(clip_rect) {
                continue;
            }
            let is_selected = selected_objects.iter().any(|id| id == &object.id);
            let is_hovered = pointer_pos.map_or(false, |p| rect_px.contains(p));
            let is_revealed = is_hovered
                || department_is_revealed(&self.objects, &object.id, selected_objects);
            if !is_revealed {
                continue; // Свернутые отделы рисуются фиксированной обложкой в третьем проходе.
            }
            // Выделенный потомок раскрывает всю цепочку отделов, поэтому
            // обложка предка не скрывает текущий объект.
            if self.department_covered_by_cover(pointer_pos, object, selected_objects) {
                continue;
            }
            let process_count = self
                .objects
                .iter()
                .filter(|o| o.kind == NodeKind::Process && o.parent.as_ref() == Some(&object.id))
                .count();
            paint_department_frame(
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

        // Process cards with containers.
        // Вычислить наложения процессов: для каждой пары пересекающихся процессов
        // оба объекта помечаются как накладывающиеся (жёлтая пунктирная рамка и
        // уведомление — на каждом объекте, где есть наложение).
        // Во время перетаскивания (Drag) наложение не вычисляется: жёлтая рамка
        // и уведомление показываются только после сброса (Drop).
        let mut is_overlap: Vec<bool> = vec![false; self.objects.len()];
        if !suppress_overlap {
            // Экранный прямоугольник объекта (тот же, что для жёлтой пунктирной рамки):
            // Процесс — карточка 512 × динамическая высота; прочие виды — рамка в пикселях экрана.
            // Учитывает текущее визуальное смещение при перетаскивании (drag_visual).
            let screen_rect_of = |o: &ObjectGeom| -> Rect {
                let mut screen_pos = self.cell_to_screen(o.rect.x, o.rect.y);
                if let Some((shift, ids)) = &drag_visual {
                    if ids.contains(&o.id) {
                        screen_pos = screen_pos + *shift;
                    }
                }
                match o.kind {
                    NodeKind::Process => Rect::from_min_size(
                        screen_pos,
                        Vec2::new(
                            512.0 * zoom,
                            crate::paint::object::process_total_height(
                                o,
                                dynamic,
                                zoom,
                                512.0 * zoom,
                            ),
                        ),
                    ),
                    _ => Rect::from_min_size(
                        screen_pos,
                        Vec2::new(o.rect.w as f32 * cell_px, o.rect.h as f32 * cell_px),
                    ),
                }
            };
            // Наложение процесса: пересечение его карточки с любым другим объектом
            // (включая Отдел). Жёлтая рамка и уведомление — одна пара, где рамка,
            // там и уведомление. Исключение: процесс, который является прямым
            // дочерним элементом отдела (obj.parent == id отдела), не считается
            // наложенным на этот отдел.
            // Сначала определяем процессы с «реальным» наложением: пересечение с
            // другим процессом или с отделом, который не является его прямым
            // родителем. Пересечение только со своим родительским отделом не
            // считается наложением.
            let mut has_real_overlap: Vec<bool> = vec![false; self.objects.len()];
            for (ia, oa) in self.objects.iter().enumerate() {
                if oa.kind != NodeKind::Process {
                    continue;
                }
                let rect_a = screen_rect_of(oa);
                for (ib, ob) in self.objects.iter().enumerate() {
                    if ia == ib {
                        continue;
                    }
                    // Пропускаем пересечение с прямым родительским отделом.
                    if ob.kind == NodeKind::Department
                        && oa.parent.as_deref() == Some(ob.id.as_str())
                    {
                        continue;
                    }
                    let rect_b = screen_rect_of(ob);
                    if rect_a.intersects(rect_b) {
                        has_real_overlap[ia] = true;
                        break;
                    }
                }
            }
            // Наложения Grupp (острова): процессы связаны цепочкой прямых
            // пересечений карточек процесс-процесс. В каждом острове рамка и
            // уведомление только на самом верхнем объекте (с наибольшим
            // индексом — отрисовывается последним, поверх остальных
            // компонента). Отдельные острова на разных частях холста — каждый
            // со своей рамкой.
            let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); self.objects.len()];
            for (ia, oa) in self.objects.iter().enumerate() {
                if oa.kind != NodeKind::Process || !has_real_overlap[ia] {
                    continue;
                }
                let rect_a = screen_rect_of(oa);
                for (ib, ob) in self.objects.iter().enumerate() {
                    if ia == ib || ob.kind != NodeKind::Process || !has_real_overlap[ib] {
                        continue;
                    }
                    let rect_b = screen_rect_of(ob);
                    if rect_a.intersects(rect_b) {
                        adjacency[ia].push(ib);
                        adjacency[ib].push(ia);
                    }
                }
            }
            let mut visited: Vec<bool> = vec![false; self.objects.len()];
            for start in 0..self.objects.len() {
                if visited[start] || !has_real_overlap[start] {
                    continue;
                }
                // BFS по компоненте связности процессов.
                let mut component: Vec<usize> = Vec::new();
                let mut queue: Vec<usize> = vec![start];
                visited[start] = true;
                while let Some(idx) = queue.pop() {
                    component.push(idx);
                    for &nb in &adjacency[idx] {
                        if !visited[nb] {
                            visited[nb] = true;
                            queue.push(nb);
                        }
                    }
                }
                // Верхний объект компонента — с наибольшим индексом.
                if let Some(&top) = component.iter().max() {
                    is_overlap[top] = true;
                }
            }
        }

        // Построить цель перемещения для каждого объекта с уведомлением о наложении.
        let mut overlap_targets: std::collections::HashMap<usize, (i32, i32)> =
            std::collections::HashMap::new();
        for (oid, tx, ty) in overlap_notifications {
            if let Some(ix) = self.objects.iter().position(|o| o.id == *oid) {
                overlap_targets.insert(ix, (*tx, *ty));
            }
        }

        let mut process_cover_indices = Vec::new();

        for (ix, object) in self.objects.iter().enumerate() {
            if object.kind != NodeKind::Process {
                continue;
            }
            // Если процесс находится внутри отдела, который показывает обложку
            // (не наведён), не рисуем процесс — обложка отдела в третьем проходе
            // перекрывает всё его содержимое. Проверяем всю цепочку родителей.
            let mut skip_process = false;
            let mut parent_id = object.parent.clone();
            while let Some(pid) = parent_id {
                if let Some(parent_obj) = self.objects.iter().find(|o| o.id == pid) {
                    if parent_obj.kind == NodeKind::Department {
                        let pr = &parent_obj.rect;
                        let mut ppos = self.cell_to_screen(pr.x, pr.y);
                        if let Some((shift, ids)) = &drag_visual {
                            if ids.contains(&parent_obj.id) {
                                ppos = ppos + *shift;
                            }
                        }
                        let prect = Rect::from_min_size(
                            ppos,
                            Vec2::new(pr.w as f32 * cell_px, pr.h as f32 * cell_px),
                        );
                        let p_hovered = pointer_pos.map_or(false, |p| prect.contains(p));
                        let p_revealed = p_hovered
                            || department_is_revealed(&self.objects, &parent_obj.id, selected_objects);
                        if !p_revealed {
                            skip_process = true;
                            break;
                        }
                        parent_id = parent_obj.parent.clone();
                    } else {
                        parent_id = parent_obj.parent.clone();
                    }
                } else {
                    break;
                }
            }
            if skip_process {
                continue;
            }

            let r = &object.rect;
            let mut screen_pos = self.cell_to_screen(r.x, r.y);
            if let Some((shift, ids)) = &drag_visual {
                if ids.contains(&object.id) {
                    screen_pos = screen_pos + *shift;
                }
            }
            // Процесс: ширина фиксирована 512px (CSS спецификация), высота динамическая.
            let card_w = 512.0 * zoom;
            let card_h = crate::paint::object::process_total_height(object, dynamic, zoom, card_w);
            let rect_px = Rect::from_min_size(screen_pos, Vec2::new(card_w, card_h));
            if !rect_px.intersects(clip_rect) {
                continue;
            }
            let is_selected = selected_objects.iter().any(|id| id == &object.id);
            let mouse_pos = pointer_pos;
            let is_hovered = mouse_pos.is_some_and(|position| rect_px.contains(position));
            if paint::cover_geometry::should_show_cover(is_hovered, is_selected) {
                process_cover_indices.push(ix);
                continue;
            }
            let result = paint_process(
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
                mouse_pos,
                is_selected,
                is_overlap[ix],
                overlap_targets.get(&ix).copied(),
                &highlighted_entries,
                self.selected_container.as_ref().and_then(|(id, direction)| {
                    (id == &object.id).then_some(*direction)
                }),
            );
            self.add_metric_hotspots.extend(result.add_hotspots);
            self.container_menu_hotspots.extend(result.menu_hotspots);
            self.drag_metric_hotspots.extend(result.drag_hotspots);
            self.container_header_hotspots
                .extend(result.header_hotspots);
            if result.overlap_confirm {
                if let Some((tx, ty)) = overlap_targets.get(&ix) {
                    self.overlap_confirms.push((object.id.clone(), [*tx, *ty]));
                }
            }
        }

        // Связи рисуются после тел карточек и показателей, но до обложек.
        paint::edge::paint_edges(
            painter,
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

        // Обложки процессов — отдельный слой поверх связей.
        for ix in process_cover_indices {
            let object = &self.objects[ix];
            let r = &object.rect;
            let mut screen_pos = self.cell_to_screen(r.x, r.y);
            if let Some((shift, ids)) = &drag_visual {
                if ids.contains(&object.id) {
                    screen_pos = screen_pos + *shift;
                }
            }
            let card_w = 512.0 * zoom;
            let card_h = crate::paint::object::process_total_height(object, dynamic, zoom, card_w);
            let rect_px = Rect::from_min_size(screen_pos, Vec2::new(card_w, card_h));
            if !rect_px.intersects(clip_rect) {
                continue;
            }
            let is_selected = selected_objects.iter().any(|id| id == &object.id);
            let result = paint_process(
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
                is_overlap[ix],
                overlap_targets.get(&ix).copied(),
                &highlighted_entries,
                self.selected_container
                    .as_ref()
                    .and_then(|(id, direction)| (id == &object.id).then_some(*direction)),
            );
            if result.overlap_confirm {
                if let Some((tx, ty)) = overlap_targets.get(&ix) {
                    self.overlap_confirms.push((object.id.clone(), [*tx, *ty]));
                }
            }
        }

        // Обложки отделов — верхний слой поверх дочерних процессов и связей.
        for object in &self.objects {
            if object.kind != NodeKind::Department {
                continue;
            }
            let r = &object.rect;
            let mut screen_pos = self.cell_to_screen(r.x, r.y);
            if let Some((shift, ids)) = &drag_visual {
                if ids.contains(&object.id) {
                    screen_pos = screen_pos + *shift;
                }
            }
            let rect_px = Rect::from_min_size(
                screen_pos,
                Vec2::new(r.w as f32 * cell_px, r.h as f32 * cell_px),
            );
            if !rect_px.intersects(clip_rect) {
                continue;
            }
            let is_hovered = pointer_pos.map_or(false, |p| rect_px.contains(p));
            let is_selected = selected_objects.iter().any(|id| id == &object.id);
            let is_revealed = is_hovered
                || department_is_revealed(&self.objects, &object.id, selected_objects);
            if is_revealed {
                continue; // Раскрытый отдел уже нарисован в первом проходе.
            }
            let cover_rect = department_cover_rect(rect_px, zoom);
            if !cover_rect.intersects(clip_rect) {
                continue;
            }
            // Отдел, прикрытый обложкой не раскрытого родительского отдела,
            // не рисуется собственной обложкой.
            if self.department_covered_by_cover(pointer_pos, object, selected_objects) {
                continue;
            }
            let process_count = self
                .objects
                .iter()
                .filter(|o| o.kind == NodeKind::Process && o.parent.as_ref() == Some(&object.id))
                .count();
            paint_department_frame(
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

        // Визуальная копия перетаскиваемого объекта под курсором — отрисовывается последней,
        // поверх всего остального. Выглядит идентично оригиналу (без изменений внешнего вида).
        // Визуальная копия целого объекта (процесс/отдел) под курсором.
        if let Some((obj, copy_pos)) = drag_visual_object {
            if obj.kind == NodeKind::Process {
                let card_w = 512.0 * zoom;
                let card_h = crate::paint::object::process_total_height(obj, dynamic, zoom, card_w);
                let rect_px = Rect::from_min_size(copy_pos, Vec2::new(card_w, card_h));
                if rect_px.intersects(clip_rect) {
                    let mut dummy_add: Vec<(String, Direction, Rect)> = Vec::new();
                    let mut dummy_menu: Vec<(String, Direction, Rect)> = Vec::new();
                    let mut dummy_header: Vec<(String, Direction, Rect)> = Vec::new();
                    let mut dummy_drag: Vec<(String, Direction, String, Rect)> = Vec::new();
                    let dummy_highlighted: HashSet<u32> = HashSet::new();
                    let _ = paint_process(
                        ui,
                        painter,
                        obj,
                        dynamic,
                        &self.theme,
                        rect_px.min.x,
                        rect_px.min.y,
                        card_w,
                        parent_department_screen_width(obj, &self.objects, cell_px),
                        zoom,
                        pointer_pos,
                        false,
                        false,
                        None,
                        &dummy_highlighted,
                        None,
                    );
                    let _ = (dummy_add, dummy_menu, dummy_header, dummy_drag);
                }
            }
        }

        // Визуальная копия строки показателя использует основной рендер строки.
        if let Some((obj_id, dir, name, row_w, copy_pos)) = drag_visual_metric {
            let rect = Rect::from_min_size(
                copy_pos,
                Vec2::new(row_w, crate::paint::constants::ROW_H_PX * zoom),
            );
            let entry = self
                .objects
                .iter()
                .find(|object| object.id == obj_id)
                .and_then(|object| {
                    let entries = match dir {
                        Direction::Request => &object.requests,
                        Direction::Result => &object.results,
                    };
                    entries.iter().find(|entry| entry.name == name)
                });
            if rect.intersects(clip_rect) {
                if let Some(entry) = entry {
                    crate::paint::row::paint_metric_row(
                        painter, rect, entry, dynamic, zoom, false, dir,
                    );
                }
            }
        }

        // Визуальная копия группы использует те же подпись и строки, что карточка.
        if let Some((_obj_id, dir, entries, width, height, copy_pos)) = drag_visual_container {
            let group_rect = Rect::from_min_size(copy_pos, Vec2::new(width, height));
            if group_rect.intersects(clip_rect) {
                painter.rect_filled(group_rect, 6.0 * zoom, crate::paint::style::PROCESS_BG);
                let label_rect = Rect::from_min_size(
                    copy_pos,
                    Vec2::new(width, crate::paint::constants::GROUP_LABEL_H_PX * zoom),
                );
                crate::paint::container::paint_container_header(
                    painter,
                    label_rect,
                    dir,
                    entries.len(),
                    zoom,
                );
                let mut row_y = label_rect.max.y + crate::paint::constants::ROW_GAP_PX * zoom;
                for entry in &entries {
                    let row_rect = Rect::from_min_size(
                        Pos2::new(copy_pos.x, row_y),
                        Vec2::new(width, crate::paint::constants::ROW_H_PX * zoom),
                    );
                    if row_rect.intersects(clip_rect) {
                        crate::paint::row::paint_metric_row(
                            painter, row_rect, entry, dynamic, zoom, false, dir,
                        );
                    }
                    row_y += (crate::paint::constants::ROW_H_PX
                        + crate::paint::constants::ROW_GAP_PX)
                        * zoom;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{FontFamily, FontId};
    use polygram_core::layout::Rect;
    use polygram_core::types::NodeKind;

    #[test]
    fn inter_named_families_resolve_and_preserve_default_families() {
        let defaults = egui::FontDefinitions::default();
        let default_proportional = defaults.families[&FontFamily::Proportional].clone();
        let default_monospace = defaults.families[&FontFamily::Monospace].clone();
        let ctx = Context::default();

        let output = ctx.run_pass(egui::RawInput::default(), |ctx| {
            register_inter_fonts(ctx);

            ctx.fonts(|fonts| {
                let definitions = fonts.definitions();
                let proportional = &definitions.families[&FontFamily::Proportional];
                assert_eq!(proportional[0], "inter_regular");
                assert_eq!(&proportional[1..], default_proportional.as_slice());
                assert_eq!(
                    definitions.families[&FontFamily::Monospace],
                    default_monospace
                );

                for font_name in ["inter_medium", "inter_semibold", "inter_bold"] {
                    let family = &definitions.families[&FontFamily::Name(font_name.into())];
                    assert_eq!(family[0], font_name);
                    assert_eq!(family[1], "inter_regular");
                    assert_eq!(&family[2..], default_proportional.as_slice());
                }
            });

            ctx.fonts_mut(|fonts| {
                for font_name in [
                    "inter_medium",
                    "inter_semibold",
                    "inter_bold",
                    "jetbrains_mono_regular",
                    "jetbrains_mono_medium",
                ] {
                    let font_id = FontId::new(13.0, FontFamily::Name(font_name.into()));
                    assert!(
                        fonts.glyph_width(&font_id, 'A') > 0.0,
                        "{font_name} did not resolve to a usable font"
                    );
                }
            });
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn reference_statuses_render_expanded_without_panics() {
        let mut canvas = Canvas::new();
        canvas
            .objects
            .push(dept("department", Rect::new(0, 0, 150, 100), None));
        let statuses = [
            StatusCode::Ok,
            StatusCode::Expected,
            StatusCode::Surplus,
            StatusCode::Expected,
            StatusCode::Surplus,
        ];
        let mut next_ix = 0;
        for (index, entry_count) in [1, 1, 1, 2].into_iter().enumerate() {
            let mut process = proc(
                &format!("process-{index}"),
                Rect::new(2 + index as i32 * 34, 8, 32, 11),
            );
            process.parent = Some("department".into());
            process.requests = (0..entry_count)
                .map(|_| {
                    let ix = next_ix;
                    next_ix += 1;
                    EntryGeom {
                        ix,
                        name: format!("metric-{ix}"),
                        title: format!("Показатель {ix}"),
                        value: polygram_core::MetricValue::Number(12.5),
                        supplied: polygram_core::MetricValue::Null,
                        unit: "шт".into(),
                    }
                })
                .collect();
            canvas.objects.push(process);
        }
        canvas.objects[3].results = vec![EntryGeom {
            ix: next_ix - 1,
            name: "surplus-result".into(),
            title: "Результат".into(),
            value: polygram_core::MetricValue::Number(15.0),
            supplied: polygram_core::MetricValue::Null,
            unit: "шт".into(),
        }];
        let dynamic = DynamicState {
            status: statuses.into(),
            required: vec![polygram_core::MetricValue::Null; next_ix as usize],
            ..Default::default()
        };
        let selected: Vec<String> = canvas
            .objects
            .iter()
            .map(|object| object.id.clone())
            .collect();
        let context = Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(1800.0, 1000.0),
        ));
        let output = context.run_ui(raw, |ctx| {
            register_inter_fonts(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                canvas.paint(
                    ui,
                    &dynamic,
                    None,
                    &selected,
                    None,
                    true,
                    &[],
                    None,
                    None,
                    None,
                );
            });
        });
        output.drop_without_applying_deltas();
        assert_eq!(canvas.drag_metric_hotspots.len(), 6);
        assert_eq!(canvas.container_header_hotspots.len(), 8);
    }

    #[test]
    fn covers_are_above_edges_and_ports_have_no_round_caps() {
        let mut canvas = Canvas::new();
        let mut source = proc("source", Rect::new(0, 0, 32, 11));
        source.results = vec![EntryGeom {
            ix: 0,
            name: "source-result".into(),
            title: "Результат".into(),
            value: polygram_core::MetricValue::Number(1.0),
            supplied: polygram_core::MetricValue::Null,
            unit: "шт".into(),
        }];
        let mut target = proc("target", Rect::new(40, 0, 32, 11));
        target.requests = vec![EntryGeom {
            ix: 1,
            name: "target-request".into(),
            title: "Запрос".into(),
            value: polygram_core::MetricValue::Null,
            supplied: polygram_core::MetricValue::Null,
            unit: "шт".into(),
        }];
        canvas.objects = vec![source, target];
        canvas.edges = vec![polygram_core::geometry::EdgeGeom {
            ix: 0,
            from: 0,
            to: 1,
        }];
        let port_radius = canvas.theme.port_radius * canvas.camera.zoom;
        let context = Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(1800.0, 1000.0),
        ));
        let mut output = context.run_ui(raw, |ctx| {
            register_inter_fonts(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                canvas.paint(
                    ui,
                    &DynamicState::default(),
                    None,
                    &[],
                    None,
                    true,
                    &[],
                    None,
                    None,
                    None,
                );
            });
        });

        let edge_paths: Vec<usize> = output
            .shapes
            .iter()
            .enumerate()
            .filter_map(|(index, clipped)| match &clipped.shape {
                egui::Shape::Path(path) if !path.closed && path.stroke.width > 0.0 => Some(index),
                _ => None,
            })
            .collect();
        let last_cover_mesh = output
            .shapes
            .iter()
            .rposition(|clipped| matches!(&clipped.shape, egui::Shape::Mesh(_)))
            .expect("covers must paint gradient meshes");
        assert!(!edge_paths.is_empty(), "edge path was not painted");
        assert!(
            edge_paths.iter().all(|index| *index < last_cover_mesh),
            "edges must be painted before covers: {edge_paths:?} vs {last_cover_mesh}"
        );
        assert!(
            !output.shapes.iter().any(|clipped| matches!(&clipped.shape,
                egui::Shape::Circle(circle) if (circle.radius - port_radius).abs() < 0.001)),
            "round port caps are not allowed"
        );
        output.drop_without_applying_deltas();
    }

    fn dept(id: &str, rect: Rect, parent: Option<&str>) -> ObjectGeom {
        ObjectGeom {
            ix: 0,
            id: id.to_owned(),
            name: id.to_owned(),
            kind: NodeKind::Department,
            rect,
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: parent.map(|p| p.to_owned()),
            icon: String::new(),
        }
    }

    fn proc(id: &str, rect: Rect) -> ObjectGeom {
        ObjectGeom {
            ix: 0,
            id: id.to_owned(),
            name: id.to_owned(),
            kind: NodeKind::Process,
            rect,
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: None,
            icon: String::new(),
        }
    }

    /// Поставить ix равным индексу в векторе (z-порядок).
    fn fix_ixs(objects: &mut Vec<ObjectGeom>) {
        for (i, o) in objects.iter_mut().enumerate() {
            o.ix = i as u32;
        }
    }

    /// Экранный rect карточки процесса (как в Canvas::paint: cell_size=16, zoom=1, card_w=512).
    fn screen_rect(o: &ObjectGeom) -> egui::Rect {
        let pos = egui::pos2(o.rect.x as f32 * 16.0, o.rect.y as f32 * 16.0);
        egui::Rect::from_min_size(pos, egui::Vec2::new(512.0, 300.0))
    }

    /// Реплика логики определения top-overlap из Canvas::paint для тестирования.
    fn top_overlap_for(objects: &[ObjectGeom]) -> Vec<bool> {
        let mut is_top = vec![false; objects.len()];
        let proc_idxs: Vec<usize> = objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.kind == NodeKind::Process)
            .map(|(i, _)| i)
            .collect();
        for ai in 0..proc_idxs.len() {
            for bi in (ai + 1)..proc_idxs.len() {
                let ia = proc_idxs[ai];
                let ib = proc_idxs[bi];
                if screen_rect(&objects[ia]).intersects(screen_rect(&objects[ib])) {
                    let top = if ia > ib { ia } else { ib };
                    is_top[top] = true;
                }
            }
        }
        is_top
    }

    #[test]
    fn child_department_covered_by_non_hovered_parent() {
        let mut canvas = Canvas::new();
        canvas
            .objects
            .push(dept("d1", Rect::new(0, 0, 30, 30), None));
        canvas
            .objects
            .push(dept("d2", Rect::new(5, 5, 16, 16), Some("d1")));
        let d2 = &canvas.objects[1];

        // Без наведения оба отдела не наведены: дочерний d2 прикрыт обложкой родителя d1.
        assert!(canvas.department_covered_by_cover(None, d2, &[]));

        // Наведён родитель d1 — обложка родителя не показывается, дочерний d2 не прикрыт.
        let pos = canvas.cell_to_screen(15, 15); // внутри rect d1
        assert!(!canvas.department_covered_by_cover(Some(pos), d2, &[]));
        // Выделение потомка также раскрывает родительскую обложку.
        assert!(!canvas.department_covered_by_cover(None, d2, &["d2".to_owned()]));
    }

    #[test]
    fn top_level_department_not_covered() {
        let mut canvas = Canvas::new();
        canvas
            .objects
            .push(dept("d1", Rect::new(0, 0, 30, 30), None));
        let d1 = &canvas.objects[0];
        assert!(!canvas.department_covered_by_cover(None, d1, &[]));
    }

    #[test]
    fn overlapping_processes_higher_index_is_top() {
        let mut canvas = Canvas::new();
        canvas.objects.push(proc("p1", Rect::new(0, 0, 16, 16)));
        canvas.objects.push(proc("p2", Rect::new(10, 10, 16, 16))); // карты наслаиваются (512px ширина)
        fix_ixs(&mut canvas.objects);
        let top = top_overlap_for(&canvas.objects);
        assert!(!top[0]);
        assert!(top[1]);
    }

    #[test]
    fn non_overlapping_processes_no_top_overlap() {
        let mut canvas = Canvas::new();
        canvas.objects.push(proc("p1", Rect::new(0, 0, 16, 16)));
        canvas.objects.push(proc("p2", Rect::new(100, 100, 16, 16))); // далеко, нет наложения
        fix_ixs(&mut canvas.objects);
        let top = top_overlap_for(&canvas.objects);
        assert!(!top[0]);
        assert!(!top[1]);
    }

    #[test]
    fn chain_overlaps_each_pair_top_is_higher_index() {
        let mut canvas = Canvas::new();
        canvas.objects.push(proc("p1", Rect::new(0, 0, 16, 16)));
        canvas.objects.push(proc("p2", Rect::new(10, 10, 16, 16))); // наслаивается на p1
        canvas.objects.push(proc("p3", Rect::new(20, 20, 16, 16))); // наслаивается на p2, не на p1
        fix_ixs(&mut canvas.objects);
        let top = top_overlap_for(&canvas.objects);
        assert!(!top[0]); // p1 проигрывает p2
        assert!(top[1]); // p2 выигрывает у p1
        assert!(top[2]); // p3 выигрывает у p2
    }
}

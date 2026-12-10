//! Состояние приложения Polygram.
//! Хранит Canvas, движок ядра, отслеживает клики по холсту, выделение объектов,
//! перетаскивание отделов за шапку, диалог переименования и диалоги показателей.
//!
//! Декомпозирован по модулям (один файл — одна ответственность):
//! - `drag`      — жизненный цикл драга объектов/контейнеров/показателей
//! - `hit_test`  — определение объекта/шапки/отдела под экранной позицией
//! - `selection` — управление выделением объектов
//! - `ui_event`  — обработка событий CentralPanel (клик, драг, selection box и т.д.)
//! - `departments` — вычисление геометрии отделов (fit_departments_to_children)
//! - `dialogs`   — модальные диалоги
//! - `interaction` — контекстное меню, диалоги показателей, переименование
//! - `navigation` — кнопки перехода к объектам за пределами видимой области
//! - `icons`     — иконки

use std::collections::HashSet;

use crate::app::log::LogCategory;
use egui::Pos2;
use polygram_canvas::{register_inter_fonts, Canvas};
use polygram_core::geometry::{EntryGeom, Geometry, ObjectGeom};
use polygram_core::types::{ContainerDirection, Direction};
use polygram_core::{runtime::Published, types::Scope, Command, Engine};

mod actions;
mod departments;
mod design;
mod dialogs;
mod drag;
mod hit_test;
mod icons;
mod interaction;
mod log;
mod mcp;
mod navigation;
mod persistence;
mod search;
mod selection;
mod sources;
mod ui_event;
mod voice;

/// Визуальная копия перетаскиваемого элемента под курсором.
/// Исключительно визуальная: не влияет на данные, состояние системы и интерактивность.
pub enum DragVisualCopy {
    /// Копия целого объекта (процесс/отдел): используется при драге контейнера/объекта.
    Object(ObjectGeom, Pos2),
    /// Копия строки показателя: используется при драге показателя внутри контейнера.
    /// `row_w` — ширина строки, совпадающая с оригинальной строкой показателя.
    MetricRow {
        obj_id: String,
        dir: Direction,
        name: String,
        row_w: f32,
        pos: Pos2,
    },
    /// Копия контейнера показателей (ЗАПРОС/РЕЗУЛЬТАТ) со всеми показателями внутри.
    /// Используется при драге шапки контейнера. `entries` — показатели контейнера,
    /// `width`/`height` — размер контейнера, совпадающий с оригиналом.
    ContainerCopy {
        obj_id: String,
        dir: Direction,
        entries: Vec<EntryGeom>,
        width: f32,
        height: f32,
        pos: Pos2,
    },
}

/// Главное состояние приложения Polygram.
pub struct PolygramApp {
    canvas: Canvas,
    /// Движок ядра Polygram (иерархия, значения, статусы, команды).
    engine: Engine,
    /// Экранная позиция последнего правого клика по холсте (открывает контекстное меню).
    right_click: Option<Pos2>,
    /// Объект, на который был сделан правый клик (если отдел или процесс).
    right_click_object: Option<String>,
    /// Конкретный показатель под правым кликом, если он перехватывает контекстное меню.
    right_click_metric: Option<dialogs::MetricTarget>,
    /// Установлены ли загрузчики изображений egui_extras (включая SVG).
    image_loaders_installed: bool,
    /// Зарегистрированы ли шрифты Inter в контексте egui.
    inter_fonts_installed: bool,
    /// Меню только что открыто правым кликом — игнорировать close-логику в этом кадре.
    menu_just_opened: bool,
    /// Активное вложенное подменю контекстного меню (только для пустого места холста).
    context_submenu: crate::app::interaction::ContextSubmenu,
    /// Выделенные объекты.
    pub selected_objects: Vec<String>,
    /// Активное подтверждение рискованного действия и результаты для агента.
    actions: actions::ActionState,
    /// Поиск объектов по названию и идентификатору.
    search: search::SearchState,
    /// Подсвеченный показатель: (id объекта, направление, имя показателя).
    pub highlighted_metric: Option<(String, polygram_core::types::Direction, String)>,
    /// Выделенный контейнер: (id родительского процесса, направление).
    pub selected_container: Option<(String, Direction)>,
    /// Объекты, которые сейчас перетаскиваются (один или группа выделенных).
    drag_objects: Vec<String>,
    /// Уведомления о наложении объектов с предложением перемещения в ближайшее свободное место.
    overlap_notifications: Vec<crate::app::interaction::overlap_notification::OverlapNotification>,
    /// Смещение курсора относительно левого верхнего угла каждого объекта в клетках.
    drag_offsets: Vec<(f32, f32)>,
    /// Начальная позиция мыши при начале драга (экран).
    drag_start_screen: Option<Pos2>,
    /// Стартовые клетки перетаскиваемых объектов (для отмены при возврате на место).
    drag_start_cells: Vec<(i32, i32)>,
    /// Отдел, над которым нависает перетаскиваемый объект.
    drag_over: Option<String>,
    /// Объект, на который наведен перетаскиваемый контейнер или показатель.
    drag_drop_target: Option<String>,
    /// Свободная клетка для призрачной копии при перетаскивании объекта в отдел.
    drag_ghost: Option<(i32, i32)>,
    /// Направление контейнера перетаскиваемого объекта (для Контейнера/Показателя).
    drag_object_dir: Option<ContainerDirection>,
    /// Визуальная копия перетаскиваемого элемента под курсором.
    drag_visual_copy: Option<DragVisualCopy>,
    /// Источник перетаскивания показателя: (id объекта, направление, имя показателя).
    drag_metric_source: Option<(String, Direction, String)>,
    /// Начальная позиция перетаскивания показателя (экран).
    drag_metric_start: Option<Pos2>,
    /// Фракционное смещение (в клетках) для плавного визуального перемещения
    /// перетаскиваемых объектов и их детей во время драга. rect остаётся
    /// привязанным к сетке (целые клетки) для логики и сброса; визуально
    /// объект сдвигается на эту фракцию при отрисовке.
    drag_visual_offset: Option<(f32, f32)>,
    /// Идентификаторы объектов, которым применять drag_visual_offset при
    /// отрисовке (перетаскиваемые + дети dragged-отделов).
    drag_visual_ids: HashSet<String>,
    /// Объект, который сейчас переименовывается.
    pub rename_target: Option<String>,
    /// Введённое новое имя для переименования.
    pub rename_input: String,
    /// Начало выделения рамкой (selection box).
    selection_box_start: Option<Pos2>,
    /// Состояние диалогов.
    dialogs: dialogs::DialogState,
    /// Состояние лога событий.
    log_state: log::LogState,
    /// Боковая панель лога открыта.
    log_panel_open: bool,
    /// Была ли боковая панель лога открыта на предыдущем кадре.
    log_panel_was_open: bool,
    /// Предыдущий зум камеры (для обнаружения начала/конца движения).
    prev_camera_zoom: f32,
    /// Предыдущее смещение камеры (для обнаружения начала/конца движения).
    prev_camera_offset: egui::Vec2,
    /// Камера в данный момент движется (зум или пан).
    camera_moving: bool,
    /// Автоматический переход камеры к объекту за пределами видимой области.
    camera_navigation: navigation::CameraNavigation,
    /// Предыдущее состояние модальных окон (чтобы логировать modal_open только один раз).
    prev_cover_modal_open: bool,
    prev_place_object_open: bool,
    prev_rename_target: bool,
    prev_edit_target: bool,
    prev_metrics_screen: bool,
    /// Кэш геометрии с прогнозами (invalidates при изменении объектов или начале драга).
    cached_geometry: Option<Geometry>,
    /// Универсальные внешние источники и их фоновая синхронизация.
    sources: sources::SourcesState,
    /// Автосохранение рабочего пространства.
    persistence: persistence::PersistenceState,
    /// Локальный канал управления запущенным экземпляром через MCP.
    mcp: Option<mcp::McpState>,
    /// Видимый контур локального голосового посредника.
    voice: voice::VoiceState,
}

impl PolygramApp {
    /// Создаёт новое состояние приложения с холстом и движком по умолчанию.
    pub fn new() -> Self {
        let saved_workspace = persistence::load();
        let mut app = Self {
            canvas: Canvas::new(),
            engine: Engine::new(),
            right_click: None,
            right_click_object: None,
            right_click_metric: None,
            image_loaders_installed: false,
            inter_fonts_installed: false,
            menu_just_opened: false,
            context_submenu: crate::app::interaction::ContextSubmenu::default(),
            selected_objects: Vec::new(),
            actions: actions::ActionState::default(),
            search: search::SearchState::default(),
            highlighted_metric: None,
            selected_container: None,
            drag_objects: Vec::new(),
            overlap_notifications: Vec::new(),
            drag_offsets: Vec::new(),
            drag_start_screen: None,
            drag_start_cells: Vec::new(),
            drag_over: None,
            drag_drop_target: None,
            drag_ghost: None,
            drag_object_dir: None,
            drag_visual_copy: None,
            drag_metric_source: None,
            drag_metric_start: None,
            drag_visual_offset: None,
            drag_visual_ids: HashSet::new(),
            rename_target: None,
            rename_input: String::new(),
            selection_box_start: None,
            dialogs: dialogs::DialogState::new(),
            log_state: log::LogState::new(),
            log_panel_open: false,
            log_panel_was_open: false,
            prev_camera_zoom: 1.0,
            prev_camera_offset: egui::Vec2::ZERO,
            camera_moving: false,
            camera_navigation: navigation::CameraNavigation::default(),
            prev_cover_modal_open: false,
            prev_place_object_open: false,
            prev_rename_target: false,
            prev_edit_target: false,
            prev_metrics_screen: false,
            cached_geometry: None,
            sources: sources::SourcesState::new(),
            persistence: persistence::PersistenceState::new(),
            mcp: None,
            voice: voice::VoiceState::default(),
        };
        app.sync_canvas_from_engine();
        if let Some(snapshot) = saved_workspace {
            if let Err(error) = persistence::restore(&mut app, snapshot) {
                eprintln!("Не удалось восстановить рабочее пространство: {error}");
            }
        }
        persistence::mark_clean(&mut app);
        app
    }

    /// Обрабатывает ответы источников и применяет значения к привязанным показателям.
    fn tick_sources(&mut self) {
        let updates = self.sources.tick();
        let mut commands = Vec::new();
        for update in updates {
            let Ok((_, entry_ix)) = self.engine.find_entry(&update.object, &update.entry) else {
                continue;
            };
            let entry = self.engine.hierarchy().object_metric(entry_ix);
            let definition = self.engine.hierarchy().metric_def(entry.metric_def);
            let value = sources::model::coerce_metric_value(&update.value, definition.kind);
            if self.engine.values().value[entry_ix.idx()] == value {
                continue;
            }
            commands.push(Command::SetValue {
                object: update.object,
                entry: update.entry,
                value,
            });
        }
        if !commands.is_empty() {
            self.apply_batch(commands);
        }
    }

    /// Выполнить команду в движке и обновить опубликованное состояние.
    pub fn apply_cmd(&mut self, cmd: Command) {
        let _ = self.engine.apply(Scope::Root, cmd);
        self.sync_canvas_from_engine();
    }

    /// Выполнить пачку команд в движке.
    pub fn apply_batch(&mut self, cmds: Vec<Command>) {
        let _ = self.engine.apply_batch(Scope::Root, cmds);
        self.sync_canvas_from_engine();
    }

    /// Синхронизировать объекты Canvas с геометрией движка (после применения команд).
    fn sync_canvas_from_engine(&mut self) {
        let mut geometry = self.engine.geometry();
        // Отдел не имеет фиксированного размера: рамка обтягивается под детей.
        crate::app::departments::fit_departments_to_children(&mut geometry, None);
        self.canvas.edges = geometry.edges;
        self.canvas.objects = geometry.objects;
        self.cached_geometry = None;
    }

    /// Последний опубликованный снимок состояния движка.
    pub fn published(&self) -> Published {
        let geometry = self.engine.geometry();
        let dynamic = self.engine.dynamic_state();
        let metric_defs = self.engine.metric_def_views();
        Published {
            rev: self.engine.rev(),
            dynamic,
            geometry,
            metric_defs,
            camera_fit_requested: self.engine.camera_fit_requested(),
            auto_screenshot: self.engine.auto_screenshot(),
        }
    }

    /// Сбросить состояние камеры: если камера двигалась, записать конечное положение
    /// перед любым другим событием. Не более двух записей камеры подряд (start + end).
    pub fn flush_camera_if_moving(&mut self) {
        if self.camera_moving {
            self.log_state.log(
                LogCategory::Ui,
                "camera_end",
                None,
                format!(
                    "Камера: конец движения, зум {:.2}, смещение ({:.0},{:.0})",
                    self.canvas.camera.zoom,
                    self.canvas.camera.offset.x,
                    self.canvas.camera.offset.y
                ),
                None,
                None,
                true,
            );
            self.camera_moving = false;
        }
    }

    /// Записать событие в лог, предварительно сбросив камеру, если она двигалась.
    /// Это гарантирует, что перед любым не-камерным событием записано последнее
    /// положение камеры, и нет трёх записей камеры подряд.
    pub fn log_event(
        &mut self,
        cat: LogCategory,
        action: impl Into<String>,
        target: Option<&str>,
        message: impl Into<String>,
        meta: Option<std::collections::HashMap<String, serde_json::Value>>,
        trace_id: Option<&str>,
        auto_scroll: bool,
    ) {
        self.flush_camera_if_moving();
        self.log_state
            .log(cat, action, target, message, meta, trace_id, auto_scroll);
    }
}

impl Default for PolygramApp {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PolygramApp {
    fn drop(&mut self) {
        self.stop_voice();
        persistence::save_now(self);
    }
}

impl eframe::App for PolygramApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Устанавливаем загрузчики изображений egui_extras (включая SVG) при первом кадре.
        if !self.image_loaders_installed {
            egui_extras::loaders::install_image_loaders(ui.ctx());
            self.image_loaders_installed = true;
        }

        // Регистрируем шрифты Inter (500/600/700) при первом кадре.
        if !self.inter_fonts_installed {
            register_inter_fonts(ui.ctx());
            self.canvas.theme.apply_egui_style(ui.ctx());
            self.inter_fonts_installed = true;
        }

        self.tick_mcp();
        self.tick_sources();
        self.tick_voice();
        let published = self.published();

        // Если открыт полноэкранный экран показателей — рисуем его вместо холста.
        if self.dialogs.show_metrics_screen {
            interaction::container_menu::render_metrics_screen(
                self,
                ui,
                &published,
                self.canvas.theme,
            );
            sources::window::render(self, ui.ctx(), &published);
            voice::render(self, ui.ctx());
            persistence::autosave(self);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }

        egui::CentralPanel::default().show(ui, |ui| {
            self.handle_canvas_panel(ui, &published);
        });

        // Боковая панель лога.
        if self.log_panel_open {
            let screen_rect = ui.ctx().viewport_rect();
            let log_window_id = egui::Id::new("log_window");
            egui::Window::new("")
                .id(log_window_id)
                .title_bar(false)
                .drag_area(egui::containers::WindowDrag::Off)
                .frame(design::window_frame(&self.canvas.theme))
                .default_pos(egui::pos2(screen_rect.right() - 380.0, 0.0))
                .default_size(egui::vec2(380.0, screen_rect.height()))
                .resizable(false)
                .collapsible(false)
                .show(ui.ctx(), |ui| {
                    let theme = &self.canvas.theme;
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: 16,
                            top: 16,
                            right: 16,
                            bottom: 10,
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                design::window_title(ui, theme, "Лог");
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if design::icon_button(
                                            ui,
                                            theme,
                                            egui_lucide::Lucide::X,
                                            "Закрыть",
                                        )
                                        .clicked()
                                        {
                                            self.log_panel_open = false;
                                        }
                                    },
                                );
                            });
                        });
                    self.log_state.render_sidebar(ui);
                });
        }
        // Обнаружение закрытия панели лога (пользователь нажал X).
        if self.log_panel_was_open && !self.log_panel_open {
            self.log_event(
                LogCategory::Ui,
                "log_panel_close",
                None,
                "Боковая панель лога закрыта".to_owned(),
                None,
                None,
                true,
            );
        }
        self.log_panel_was_open = self.log_panel_open;
        // Границы экрана в клетках для уведомления о наложении.
        let clip = ui.clip_rect();
        let camera = &self.canvas.camera;
        let cell_size = self.canvas.cell_size;
        let world_left = camera.offset.x + clip.left() / camera.zoom;
        let world_right = camera.offset.x + clip.right() / camera.zoom;
        let world_top = camera.offset.y + clip.top() / camera.zoom;
        let world_bottom = camera.offset.y + clip.bottom() / camera.zoom;
        let screen_bounds = crate::app::interaction::overlap_notification::ScreenCellBounds {
            min_x: (world_left / cell_size).floor() as i32,
            max_x: (world_right / cell_size).ceil() as i32,
            min_y: (world_top / cell_size).floor() as i32,
            max_y: (world_bottom / cell_size).ceil() as i32,
        };
        interaction::context_menu(
            self,
            ui.ctx(),
            &published,
            self.canvas.theme,
            &screen_bounds,
        );
        interaction::add_metric::handle_add_metric_dialog(self, ui.ctx(), &published);
        interaction::metric_menu::render_editor(self, ui.ctx());
        interaction::rename_dialog(self, ui.ctx());
        interaction::rename::inline_rename_editor(self, ui.ctx(), &published);
        interaction::place_object::handle_place_object_confirm(self, ui.ctx(), &published);
        interaction::cover_modal::render_cover_modal(self, ui.ctx());
        sources::window::render(self, ui.ctx(), &published);
        voice::render(self, ui.ctx());
        search::render(self, ui.ctx());
        actions::render_confirmation(self, ui.ctx());
        persistence::autosave(self);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));

        // request_repaint() НЕ вызывается безусловно каждый кадр.
        // Вызывается только при реальном изменении состояния:
        // - перемещение камеры (в handle_camera)
        // - драг объекта (в update_drag_objects)
        // - открытие/закрытие диалогов (в interaction модулях)
        // Это устраняет фризы от непрерывного максимального FPS.
    }
}

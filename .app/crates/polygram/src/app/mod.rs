//! Состояние приложения Polygram и синхронизация движка с холстом.
//! Кадр, нативное окно, жизненный цикл и взаимодействия вынесены в отдельные модули.

use std::collections::HashSet;

use crate::app::log::LogCategory;
use egui::Pos2;
use polygram_canvas::Canvas;
use polygram_core::geometry::{EntryGeom, Geometry, ObjectGeom};
use polygram_core::types::{ContainerDirection, Direction, NodeKind};
use polygram_core::{runtime::Published, types::Scope, Command, Engine};

mod acceptance;
mod accounts;
mod actions;
mod application;
mod autostart;
mod background;
mod backups;
mod backups_window;
mod chat_actions;
mod claude;
mod connection;
mod controls;
mod department_work;
mod description;
mod conversation;
mod departments;
mod design;
mod dialogs;
mod drag;
mod frame;
mod guide;
mod history;
mod hit_test;
mod icons;
mod id;
mod interaction;
mod keys;
mod log;
mod log_panel;
mod lost_map;
mod calendar;
mod node_memory;
mod poly_helper;
mod poly_memory;
mod skills;
mod map_settings;
mod mcp;
mod meetings;
mod native_window;
mod notices;
mod open_path;
mod navigation;
mod node_agents;
mod paths;
mod persistence;
mod runs;
mod screen_bounds;
mod selection;
mod settings_window;
mod shared_map;
mod sidebar;
mod sources;
mod spending;
mod ui_event;
mod updates;
mod usage;
mod voice;

#[cfg(test)]
mod test_support;

pub use paths::prepare as prepare_paths;

/// Визуальная копия перетаскиваемого элемента под курсором.
/// Исключительно визуальная: не влияет на данные, состояние системы и интерактивность.
pub enum DragVisualCopy {
    /// Копия целого объекта (процесс/отдел): используется при драге контейнера/объекта.
    Object(ObjectGeom, Pos2),
    /// Копия строки показателя: используется при драге показателя внутри контейнера.
    MetricRow {
        obj_id: String,
        dir: Direction,
        name: String,
        row_w: f32,
        pos: Pos2,
    },
    /// Копия контейнера показателей со всеми показателями внутри.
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
    /// Экранная позиция последнего правого клика по холсте.
    right_click: Option<Pos2>,
    /// Объект, на который был сделан правый клик.
    right_click_object: Option<String>,
    /// Конкретный показатель под правым кликом.
    right_click_metric: Option<dialogs::MetricTarget>,
    /// Список Процессов, связанных с нажатым показателем.
    linked_processes: Option<interaction::linked_processes::LinkedProcesses>,
    image_loaders_installed: bool,
    inter_fonts_installed: bool,
    menu_just_opened: bool,
    context_submenu: crate::app::interaction::ContextSubmenu,
    /// Выделенные объекты.
    pub selected_objects: Vec<String>,
    actions: actions::ActionState,
    /// Подсвеченный показатель: (id объекта, направление, имя показателя).
    pub highlighted_metric: Option<(String, Direction, String)>,
    /// Выделенный контейнер: (id родительского процесса, направление).
    pub selected_container: Option<(String, Direction)>,
    drag_objects: Vec<String>,
    overlap_notifications: Vec<crate::app::interaction::overlap_notification::OverlapNotification>,
    drag_offsets: Vec<(f32, f32)>,
    drag_start_screen: Option<Pos2>,
    drag_start_cells: Vec<(i32, i32)>,
    drag_over: Option<String>,
    drag_drop_target: Option<String>,
    drag_ghost: Option<(i32, i32)>,
    drag_object_dir: Option<ContainerDirection>,
    drag_visual_copy: Option<DragVisualCopy>,
    drag_metric_source: Option<(String, Direction, String)>,
    drag_metric_start: Option<Pos2>,
    /// Фракционное смещение для плавной отрисовки drag без изменения сеточной геометрии.
    drag_visual_offset: Option<(f32, f32)>,
    drag_visual_ids: HashSet<String>,
    pub rename_target: Option<String>,
    pub rename_input: String,
    selection_box_start: Option<Pos2>,
    dialogs: dialogs::DialogState,
    log_state: log::LogState,
    log_panel_open: bool,
    log_panel_was_open: bool,
    prev_camera_zoom: f32,
    prev_camera_offset: egui::Vec2,
    camera_moving: bool,
    camera_navigation: navigation::CameraNavigation,
    prev_cover_modal_open: bool,
    prev_place_object_open: bool,
    prev_rename_target: bool,
    prev_edit_target: bool,
    cached_geometry: Option<Geometry>,
    sources: sources::SourcesState,
    /// Последняя геометрия обычного окна для восстановления после Full Screen.
    window: persistence::NativeWindowSnapshot,
    startup_fullscreen_pending: bool,
    /// Polygram открыли свёрнутым: вместе с Windows или после обновления.
    startup_minimize_pending: bool,
    pub(crate) notices: notices::Notices,
    background: background::Background,
    persistence: persistence::PersistenceState,
    mcp: Option<mcp::McpState>,
    agent_access: mcp::agent::AgentAccess,
    connection: connection::Connection,
    voice: voice::VoiceState,
    claude: claude::ClaudeState,
    /// Следующее сообщение узлу пришло от внешнего помощника, а не от агента Polygram.
    outside_message: bool,
    memory: poly_memory::Memory,
    sidebar: sidebar::SidebarState,
    pub(crate) meetings: meetings::Meetings,
    runs: runs::RunsState,
    history: history::History,
    /// Карта не прочиталась, и человек ещё не выбрал копию.
    lost_map: Option<lost_map::LostMap>,
    backups_ui: backups_window::BackupsUi,
    updates: updates::UpdateState,
    settings_window: settings_window::SettingsWindow,
    accounts: accounts::Accounts,
    keys: keys::Keys,
    guide: guide::Guide,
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
            linked_processes: None,
            image_loaders_installed: false,
            inter_fonts_installed: false,
            menu_just_opened: false,
            context_submenu: crate::app::interaction::ContextSubmenu::default(),
            selected_objects: Vec::new(),
            actions: actions::ActionState::default(),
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
            cached_geometry: None,
            sources: sources::SourcesState::new(),
            window: persistence::NativeWindowSnapshot::default(),
            startup_fullscreen_pending: true,
            startup_minimize_pending: autostart::starts_minimized(),
            notices: notices::Notices::default(),
            background: background::Background::default(),
            persistence: persistence::PersistenceState::new(),
            mcp: None,
            agent_access: mcp::agent::AgentAccess::default(),
            connection: connection::Connection::default(),
            voice: voice::VoiceState::default(),
            claude: claude::ClaudeState::default(),
            outside_message: false,
            memory: poly_memory::Memory::default(),
            sidebar: sidebar::SidebarState::default(),
            meetings: meetings::Meetings::default(),
            runs: runs::RunsState::default(),
            history: history::History::default(),
            lost_map: None,
            backups_ui: backups_window::BackupsUi::default(),
            updates: updates::UpdateState::default(),
            settings_window: settings_window::SettingsWindow::default(),
            accounts: accounts::Accounts::default(),
            keys: keys::Keys::default(),
            guide: guide::Guide::default(),
        };
        app.sync_canvas_from_engine();
        let restored = saved_workspace.and_then(|snapshot| snapshot.map_or(Ok(()), |snapshot| persistence::restore(&mut app, snapshot)));
        if let Err(error) = restored {
            eprintln!("Карта не открылась: {error}");
            app.lose_map(error);
        }
        persistence::mark_clean(&mut app);
        app
    }

    /// Обрабатывает ответы источников и применяет значения к привязанным показателям.
    fn tick_sources(&mut self) {
        self.tick_finder();
        // Открытые источники опрашивает сервер, а источники с ключом — компьютер, где ключ введён.
        let updates = self.sources.tick(self.claude.server_refreshes_sources());
        let mut services: std::collections::BTreeMap<String, Vec<_>> = std::collections::BTreeMap::new();
        for update in updates {
            services.entry(update.source.clone()).or_default().push(update);
        }
        for (id, updates) in services {
            let name = self.sources.registry().get(&id).map(sources::window::source_name).unwrap_or_default();
            self.apply_updates(&name, updates);
        }
    }

    fn apply_updates(&mut self, service: &str, updates: Vec<sources::model::BoundValueUpdate>) {
        let mut commands = Vec::new();
        for update in updates {
            let result = self.engine.find_entry_in_direction(
                &update.object,
                &update.entry,
                Direction::Result,
            );
            let request = self.engine.find_entry_in_direction(
                &update.object,
                &update.entry,
                Direction::Request,
            );
            let resolved = match (result, request) {
                (Ok(result), Err(_)) => Some((result.1, Direction::Result)),
                (Err(_), Ok(request)) => Some((request.1, Direction::Request)),
                _ => self
                    .engine
                    .find_entry(&update.object, &update.entry)
                    .ok()
                    .map(|(_, entry)| {
                        let direction = self.engine.hierarchy().object_metric(entry).direction;
                        (entry, direction)
                    }),
            };
            let Some((entry_ix, direction)) = resolved else {
                continue;
            };
            let entry = self.engine.hierarchy().object_metric(entry_ix);
            let definition = self.engine.hierarchy().metric_def(entry.metric_def);
            let value = sources::model::coerce_metric_value(&update.value, definition.kind);
            let current = if entry.direction == Direction::Result {
                &self.engine.values().value[entry_ix.idx()]
            } else {
                &self.engine.values().given[entry_ix.idx()]
            };
            if *current == value {
                continue;
            }
            commands.push(if entry.direction == Direction::Result {
                Command::SetValue {
                    object: update.object,
                    entry: update.entry,
                    value,
                }
            } else {
                // Сервис говорит, сколько уже есть. Сколько нужно, решает человек.
                Command::SetSupplied {
                    object: update.object,
                    entry: update.entry,
                    value,
                }
            });
        }
        if !commands.is_empty() {
            self.record_user();
            self.apply_batch(commands);
            self.record_service(service);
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

    /// Синхронизировать объекты Canvas с геометрией движка.
    fn sync_canvas_from_engine(&mut self) {
        let mut geometry = self.engine.geometry();
        crate::app::departments::fit_departments_to_children(&mut geometry, None);
        // Единственное место, через которое проходит каждый новый объект: меню, перетаскивание, агент.
        for object in &geometry.objects {
            if matches!(object.kind, NodeKind::Department | NodeKind::Process)
                && !self.canvas.objects.iter().any(|known| known.id == object.id)
            {
                self.sidebar.assign_new_node(&object.id);
            }
        }
        // Карту меняют и посреди перетаскивания: подключение, агент. То, что держат мышью, остаётся под курсором.
        if self.drag_start_screen.is_some() && self.drag_object_dir.is_none() {
            for object in geometry.objects.iter_mut().filter(|object| self.drag_visual_ids.contains(&object.id)) {
                if let Some(held) = self.canvas.objects.iter().find(|held| held.id == object.id) {
                    (object.rect.x, object.rect.y) = (held.rect.x, held.rect.y);
                }
            }
        }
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

    /// Отмечает показатели, чей внешний источник давно не отвечал.
    fn mark_stale(&self, published: &mut Published) {
        for binding in self.sources.stale_bindings() {
            let Ok((_, entry)) = self.engine.find_entry(&binding.object, &binding.entry) else { continue };
            let stale = &mut published.dynamic.stale;
            stale.resize(published.dynamic.value.len(), false);
            if let Some(stale) = stale.get_mut(entry.idx()) {
                *stale = true;
            }
        }
    }

    /// Записывает конечное положение камеры перед любым другим событием.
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
        persistence::save_now(self);
        self.runs.stop_images();
        self.stop_voice();
    }
}

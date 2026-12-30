//! Состояние приложения Polygram и синхронизация движка с холстом.
//! Кадр, нативное окно, жизненный цикл и взаимодействия вынесены в отдельные модули.

use std::collections::HashSet;

use crate::app::log::LogCategory;
use egui::Pos2;
use polygram_canvas::Canvas;
use polygram_core::geometry::{EntryGeom, Geometry, ObjectGeom};
use polygram_core::types::{ContainerDirection, Direction, NodeKind};
use polygram_core::{runtime::Published, types::Scope, Command, Engine};

mod values_in;

mod acceptance;
mod accounts;
mod actions;
mod application;
mod autostart;
mod background;
mod backups;
mod backups_window;
mod calendar;
mod chat_actions;
mod claude;
mod connection;
mod controls;
mod conversation;
mod department_work;
mod departments;
mod description;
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
mod map_settings;
mod mcp;
mod meetings;
mod native_window;
mod navigation;
mod node_agents;
mod node_memory;
mod notices;
mod open_path;
mod paths;
mod persistence;
mod poly_helper;
mod poly_memory;
mod runs;
mod screen_bounds;
mod selection;
mod settings_window;
mod shared_map;
mod sidebar;
mod skills;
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
    pub(crate) menu: interaction::MenuState,
    /// Выделенные объекты.
    pub selected_objects: Vec<String>,
    actions: actions::ActionState,
    /// Подсвеченный показатель: (id объекта, направление, имя показателя).
    pub highlighted_metric: Option<(String, Direction, String)>,
    /// Выделенный контейнер: (id родительского процесса, направление).
    pub selected_container: Option<(String, Direction)>,
    pub(crate) drag: drag::DragState,
    overlap_notifications: Vec<crate::app::interaction::overlap_notification::OverlapNotification>,
    pub(crate) rename: dialogs::RenameState,
    selection_box_start: Option<Pos2>,
    dialogs: dialogs::DialogState,
    log_state: log::LogState,
    log_panel_open: bool,
    log_panel_was_open: bool,
    pub(crate) camera_seen: ui_event::CameraSeen,
    camera_navigation: navigation::CameraNavigation,
    pub(crate) opened: dialogs::OpenedDialogs,
    cached_geometry: Option<Geometry>,
    sources: sources::SourcesState,
    /// Последняя геометрия обычного окна для восстановления после Full Screen.
    window: persistence::NativeWindowSnapshot,
    pub(crate) startup: native_window::Startup,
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
            menu: interaction::MenuState::default(),
            selected_objects: Vec::new(),
            actions: actions::ActionState::default(),
            highlighted_metric: None,
            selected_container: None,
            drag: drag::DragState::default(),
            overlap_notifications: Vec::new(),
            rename: dialogs::RenameState::default(),
            selection_box_start: None,
            dialogs: dialogs::DialogState::new(),
            log_state: log::LogState::new(),
            log_panel_open: false,
            log_panel_was_open: false,
            camera_seen: ui_event::CameraSeen {
                zoom: 1.0,
                ..Default::default()
            },
            camera_navigation: navigation::CameraNavigation::default(),
            opened: dialogs::OpenedDialogs::default(),
            cached_geometry: None,
            sources: sources::SourcesState::new(),
            window: persistence::NativeWindowSnapshot::default(),
            startup: native_window::Startup {
                fullscreen: true,
                minimize: autostart::starts_minimized(),
                ..Default::default()
            },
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
        let restored = saved_workspace.and_then(|snapshot| {
            snapshot.map_or(Ok(()), |snapshot| persistence::restore(&mut app, snapshot))
        });
        if let Err(error) = restored {
            eprintln!("Карта не открылась: {error}");
            app.lose_map(error);
        }
        persistence::mark_clean(&mut app);
        app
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
                && !self
                    .canvas
                    .objects
                    .iter()
                    .any(|known| known.id == object.id)
            {
                self.sidebar.assign_new_node(&object.id);
            }
        }
        // Карту меняют и посреди перетаскивания: подключение, агент. То, что держат мышью, остаётся под курсором.
        if self.drag.start_screen.is_some() && self.drag.object_dir.is_none() {
            for object in geometry
                .objects
                .iter_mut()
                .filter(|object| self.drag.visual_ids.contains(&object.id))
            {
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
            let Ok((_, entry)) = self.engine.find_entry(&binding.object, &binding.entry) else {
                continue;
            };
            let stale = &mut published.dynamic.stale;
            stale.resize(published.dynamic.value.len(), false);
            if let Some(stale) = stale.get_mut(entry.idx()) {
                *stale = true;
            }
        }
    }

    /// Записывает конечное положение камеры перед любым другим событием.
    pub fn flush_camera_if_moving(&mut self) {
        if self.camera_seen.moving {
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
            self.camera_seen.moving = false;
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

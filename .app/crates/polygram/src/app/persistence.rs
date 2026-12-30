//! Версионированное сохранение рабочего пространства с атомарной заменой файла.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use polygram_core::{Command, Direction, Engine, Scope};
use serde::{Deserialize, Serialize};

use super::backups::{BackupKind, BackupStore};
use super::history::HistorySnapshot;
use super::runs::RunsSnapshot;
use super::sidebar::{note_files::Vault, SidebarSnapshot};
use super::sources::{SourcesSnapshot, SourcesState};
use super::voice::{ModelCapability, ModelProvider, VoiceMode};
use super::PolygramApp;

mod snapshot;
pub use snapshot::*;

const SCHEMA_VERSION: u32 = 1;
const WORKSPACE_FILE: &str = "polygram.workspace.json";

/// Чем закончилась запись в фоне.
struct Written {
    camera: CameraSnapshot,
    view: ViewSnapshot,
    backups: BackupStore,
    result: Result<(), String>,
}

/// Карту пишет отдельный поток: экран её не ждёт.
#[derive(Default)]
enum Writer {
    #[default]
    Idle,
    Busy(JoinHandle<Written>),
    Done(Box<Written>),
}

/// Состояние автосохранения и сигнатуры последнего записанного кадра.
pub struct PersistenceState {
    path: PathBuf,
    last_check: Instant,
    last_engine_rev: u64,
    last_history: u64,
    last_sources_rev: u64,
    last_camera: CameraSnapshot,
    last_view: ViewSnapshot,
    /// Версионные копии рабочего файла вне репозитория.
    pub(crate) backups: BackupStore,
    /// Запись запрещена: на диск уже положена восстановленная копия,
    /// и текущее состояние не должно её затереть до перезапуска.
    frozen: bool,
    /// Сколько раз карта сохранена: по нему видно, что она могла измениться.
    saves: u64,
    writer: Mutex<Writer>,
}

impl Drop for PersistenceState {
    fn drop(&mut self) {
        self.settle();
    }
}

impl PersistenceState {
    /// Дожидается записи в фоне: после этого файл карты можно читать и заменять.
    fn settle(&self) {
        let mut writer = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *writer = match std::mem::take(&mut *writer) {
            // Поток мог упасть: следующее сохранение запишет карту целиком.
            Writer::Busy(thread) => thread
                .join()
                .map_or(Writer::Idle, |written| Writer::Done(Box::new(written))),
            other => other,
        };
    }

    fn writing(&self) -> bool {
        matches!(&*self.writer.lock().unwrap_or_else(|poisoned| poisoned.into_inner()), Writer::Busy(thread) if !thread.is_finished())
    }

    /// Принимает итог записи в фоне. `false` — карта не записана.
    fn finish(&mut self) -> bool {
        self.settle();
        let writer = std::mem::take(
            self.writer
                .get_mut()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        let Writer::Done(written) = writer else {
            return true;
        };
        self.backups = written.backups;
        (self.last_camera, self.last_view) = (written.camera, written.view);
        written
            .result
            .inspect_err(|error| eprintln!("Не удалось сохранить рабочее пространство: {error}"))
            .is_ok()
    }

    pub(crate) fn saves(&self) -> u64 {
        self.saves
    }

    /// Прежняя папка вложений заметок рядом с файлом карты.
    pub(crate) fn attachments(&self) -> PathBuf {
        let path = std::path::absolute(&self.path).unwrap_or_else(|_| self.path.clone());
        path.with_file_name("polygram.attachments")
    }

    /// Создаёт хранилище в рабочей папке приложения.
    pub fn new() -> Self {
        let path = configured_workspace_path();
        Self {
            backups: BackupStore::for_workspace(&path),
            frozen: false,
            saves: 0,
            path,
            last_check: Instant::now(),
            last_engine_rev: 0,
            last_history: 0,
            last_sources_rev: 0,
            last_camera: CameraSnapshot::default(),
            last_view: ViewSnapshot::default(),
            writer: Mutex::default(),
        }
    }
}

fn configured_workspace_path() -> PathBuf {
    std::env::var_os("POLYGRAM_WORKSPACE_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(WORKSPACE_FILE))
}

/// Делает копию при запуске и загружает карту. Повреждённую карту сам не подменяет:
/// копию выбирает человек на экране «Карта не открылась».
pub fn load() -> Result<Option<WorkspaceSnapshot>, String> {
    let path = configured_workspace_path();
    let mut backups = BackupStore::for_workspace(&path);
    if let Err(error) = backups.capture(&path, BackupKind::Startup) {
        eprintln!("Резервная копия при запуске не создана: {error}");
    }
    if !path.exists() {
        // Сбой между двумя переименованиями при сохранении оставляет только предыдущую копию.
        return if backup_path(&path).exists() {
            Err("файла карты нет на месте".to_owned())
        } else {
            Ok(None)
        };
    }
    let snapshot = read_snapshot(&path)?;
    backup_before_migration(&path, &mut backups, &snapshot);
    Ok(Some(snapshot))
}

/// Прежняя переписка раскладывается по сессиям только после отдельной копии карты.
fn backup_before_migration(path: &Path, backups: &mut BackupStore, snapshot: &WorkspaceSnapshot) {
    if !snapshot.view.sidebar.needs_session_migration() {
        return;
    }
    if let Err(error) = backups.capture(path, BackupKind::BeforeMigration) {
        eprintln!("Копия перед переносом переписки в сессии не создана: {error}");
    }
}

/// Задачи из старой копии уже могли выполниться: второй раз их не запускают.
fn without_waiting(mut snapshot: WorkspaceSnapshot) -> WorkspaceSnapshot {
    snapshot.waiting.clear();
    snapshot
}

pub(crate) fn freeze(app: &mut PolygramApp) {
    app.persistence.finish();
    app.persistence.frozen = true;
}

pub(crate) fn unfreeze(app: &mut PolygramApp) {
    app.persistence.frozen = false;
}

/// Версия карты перед последним сохранением.
pub(crate) fn previous_copy(app: &PolygramApp) -> PathBuf {
    app.persistence.settle();
    backup_path(&app.persistence.path)
}

/// Сколько Процессов в файле карты; `None` — он не открывается.
pub(crate) fn processes_in(path: &Path) -> Option<usize> {
    super::lost_map::processes(read_snapshot(path).ok()?.commands)
}

pub(crate) fn read_snapshot(path: &Path) -> Result<WorkspaceSnapshot, String> {
    let data = std::fs::read(path).map_err(|error| error.to_string())?;
    let snapshot: WorkspaceSnapshot =
        serde_json::from_slice(&data).map_err(|error| error.to_string())?;
    if snapshot.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "неподдерживаемая версия {}",
            snapshot.schema_version
        ));
    }
    Ok(snapshot)
}

/// Восстанавливает снимок в уже созданное приложение.
pub fn restore(app: &mut PolygramApp, snapshot: WorkspaceSnapshot) -> Result<(), String> {
    snapshot.restore(app)
}

/// Отмечает загруженное состояние чистым, чтобы не перезаписывать его первым кадром.
pub fn mark_clean(app: &mut PolygramApp) {
    let snapshot = WorkspaceSnapshot::capture(app);
    let engine_rev = app.engine.rev();
    let sources_rev = app.sources.registry().revision();
    app.persistence.last_engine_rev = engine_rev;
    app.persistence.last_sources_rev = sources_rev;
    app.persistence.last_camera = snapshot.camera;
    app.persistence.last_view = snapshot.view;
}

/// Сохраняет изменения не чаще двух раз в секунду, включая открытые окна.
pub fn autosave(app: &mut PolygramApp) {
    if app.persistence.last_check.elapsed() < Duration::from_millis(500) {
        return;
    }
    if app.persistence.frozen || app.persistence.writing() {
        return;
    }
    app.persistence.last_check = Instant::now();
    let written = app.persistence.finish();
    let snapshot = WorkspaceSnapshot::capture(app);
    let same = written
        && app.persistence.last_engine_rev == app.engine.rev()
        && app.persistence.last_history == app.history.revision
        && app.persistence.last_sources_rev == app.sources.registry().revision()
        && app.persistence.last_view == snapshot.view
        && app.sidebar.notes.disk.stored();
    if !same || app.persistence.last_camera != snapshot.camera {
        // Камера у каждого компьютера своя: ради неё карту с сервером не сверяют.
        app.persistence.saves += u64::from(!same);
        save_behind(app, snapshot);
    }
}

/// Записывает карту, не задерживая экран.
fn save_behind(app: &mut PolygramApp, mut snapshot: WorkspaceSnapshot) {
    if !app.sidebar.notes.disk.stored() {
        // Копия берёт прежние тексты заметок из их файлов, поэтому делается до записи новых.
        let path = app.persistence.path.clone();
        app.persistence.backups.before_save(&path, None);
        app.store_notes();
    }
    let path = app.persistence.path.clone();
    let in_map = app.sidebar.notes.in_map();
    app.persistence.last_engine_rev = app.engine.rev();
    app.persistence.last_history = app.history.revision;
    app.persistence.last_sources_rev = app.sources.registry().revision();
    let mut backups = app.persistence.backups.clone();
    let thread = std::thread::spawn(move || {
        backups.before_save(&path, None);
        let notes = std::mem::replace(&mut snapshot.view.sidebar.notes, in_map);
        let result = serde_json::to_vec_pretty(&snapshot)
            .map_err(|error| error.to_string())
            .and_then(|data| {
                backups.before_save(&path, Some(data.len()));
                write_bytes(&path, &data)
            });
        snapshot.view.sidebar.notes = notes;
        Written {
            camera: snapshot.camera,
            view: snapshot.view,
            backups,
            result,
        }
    });
    app.persistence.writer = Mutex::new(Writer::Busy(thread));
}

/// Немедленно записывает текущее состояние с временным файлом и резервной копией.
pub fn save_now(app: &mut PolygramApp) {
    if app.persistence.frozen {
        return;
    }
    if let Err(error) = save_now_result(app) {
        eprintln!("Не удалось сохранить рабочее пространство: {error}");
    }
}

/// Подтверждает durable-сохранение или возвращает ошибку вызывающему контуру.
pub fn save_now_result(app: &mut PolygramApp) -> Result<(), String> {
    if app.persistence.frozen {
        return Err(
            "Сохранение приостановлено: восстановленная копия ждёт перезапуска Polygram."
                .to_owned(),
        );
    }
    app.persistence.finish();
    let path = app.persistence.path.clone();
    // Копия берёт прежние тексты заметок из их файлов, поэтому делается до записи новых.
    app.persistence.backups.before_save(&path, None);
    app.store_notes();
    let mut snapshot = WorkspaceSnapshot::capture(app);
    let notes = std::mem::replace(&mut snapshot.view.sidebar.notes, app.sidebar.notes.in_map());
    let data = serde_json::to_vec_pretty(&snapshot).map_err(|error| error.to_string())?;
    snapshot.view.sidebar.notes = notes;
    app.persistence.backups.before_save(&path, Some(data.len()));
    write_bytes(&path, &data)?;
    app.persistence.last_engine_rev = app.engine.rev();
    app.persistence.last_history = app.history.revision;
    app.persistence.last_sources_rev = app.sources.registry().revision();
    app.persistence.last_camera = snapshot.camera;
    app.persistence.last_view = snapshot.view;
    app.persistence.saves += 1;
    Ok(())
}

#[cfg(test)]
fn write_snapshot(path: &Path, snapshot: &WorkspaceSnapshot) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(snapshot).map_err(|error| error.to_string())?;
    write_bytes(path, &data)
}

fn write_bytes(path: &Path, data: &[u8]) -> Result<(), String> {
    let temporary = path.with_file_name("polygram.workspace.tmp");
    let backup = backup_path(path);
    std::fs::write(&temporary, data).map_err(|error| error.to_string())?;
    if backup.exists() {
        std::fs::remove_file(&backup).map_err(|error| error.to_string())?;
    }
    if path.exists() {
        std::fs::rename(path, &backup).map_err(|error| error.to_string())?;
    }
    if let Err(error) = std::fs::rename(&temporary, path) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, path);
        }
        return Err(error.to_string());
    }
    Ok(())
}

pub(crate) fn map_file(app: &PolygramApp) -> PathBuf {
    app.persistence.settle();
    app.persistence.path.clone()
}

/// Файл рядом с картой.
pub(crate) fn beside(app: &PolygramApp, name: &str) -> PathBuf {
    app.persistence.path.with_file_name(name)
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_file_name("polygram.workspace.backup.json")
}

/// Сохраняет текущее состояние и делает версионную копию заданного вида.
/// Карта целиком для копии в интернете. Ключей и паролей в ней нет: они в хранилище Windows.
pub(crate) fn copy_for_internet(app: &PolygramApp) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&without_waiting(WorkspaceSnapshot::capture(app)))
        .map_err(|error| error.to_string())
}

pub(crate) fn backup_now(
    app: &mut PolygramApp,
    kind: BackupKind,
) -> Result<Option<PathBuf>, String> {
    save_now_result(app)?;
    let path = app.persistence.path.clone();
    app.persistence.backups.capture(&path, kind)
}

/// Кладёт проверенную копию на место рабочего файла и замораживает запись,
/// чтобы текущее состояние не затёрло её до перезапуска.
/// Перед этим текущее состояние сохраняется копией «Перед восстановлением».
pub(crate) fn replace_with_backup(app: &mut PolygramApp, backup: &Path) -> Result<(), String> {
    let snapshot = read_snapshot(backup).map_err(|error| format!("Копия не читается: {error}"))?;
    if let Err(error) = save_now_result(app) {
        eprintln!("Текущее состояние не сохранено перед восстановлением: {error}");
    }
    let path = app.persistence.path.clone();
    app.persistence
        .backups
        .capture(&path, BackupKind::BeforeRestore)
        .map_err(|error| format!("Не удалось сохранить текущее состояние копией: {error}"))?;
    let data = if snapshot.waiting.is_empty() {
        std::fs::read(backup).map_err(|error| error.to_string())?
    } else {
        serde_json::to_vec_pretty(&without_waiting(snapshot)).map_err(|error| error.to_string())?
    };
    write_bytes(&path, &data)?;
    app.persistence.frozen = true;
    Ok(())
}

/// Запись заморожена после восстановления.
pub(crate) fn is_frozen(app: &PolygramApp) -> bool {
    app.persistence.frozen
}

#[cfg(test)]
pub(crate) fn set_path_for_tests(app: &mut PolygramApp, path: PathBuf) {
    let root = path
        .parent()
        .map(|parent| parent.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"));
    app.persistence.finish();
    app.persistence.backups = BackupStore::in_root(&root, &path);
    app.persistence.path = path;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sources::SourcesState;

    fn snapshot(camera_zoom: f32) -> WorkspaceSnapshot {
        WorkspaceSnapshot {
            schema_version: SCHEMA_VERSION,
            commands: Vec::new(),
            sources: SourcesState::new().snapshot(),
            camera: CameraSnapshot {
                zoom: camera_zoom,
                ..CameraSnapshot::default()
            },
            view: ViewSnapshot::default(),
            production: RunsSnapshot::default(),
            history: HistorySnapshot::default(),
            waiting: Vec::new(),
        }
    }

    #[test]
    fn atomic_write_keeps_previous_good_copy() {
        let directory =
            std::env::temp_dir().join(format!("polygram_workspace_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create test directory");
        let path = directory.join(WORKSPACE_FILE);
        write_snapshot(&path, &snapshot(1.0)).expect("write primary snapshot");
        write_snapshot(&path, &snapshot(2.0)).expect("replace primary snapshot");

        assert_eq!(
            read_snapshot(&path).expect("read new primary").camera.zoom,
            2.0
        );
        assert_eq!(
            read_snapshot(&backup_path(&path))
                .expect("read previous backup")
                .camera
                .zoom,
            1.0
        );
        std::fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn workspace_restore_recovers_map_values_camera_and_open_views() {
        let directory =
            std::env::temp_dir().join(format!("polygram_restore_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create test directory");
        let path = directory.join(WORKSPACE_FILE);
        let mut original = PolygramApp::new();
        original.persistence.path = path.clone();
        original.engine = Engine::new();
        original.sources = SourcesState::new();
        original.apply_cmd(Command::AddObject {
            id: Some("process".to_owned()),
            name: "Публичный канал".to_owned(),
            kind: polygram_core::NodeKind::Process,
            author: None,
            at: Some([4, 6]),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        });
        original.apply_cmd(Command::AddMetricDef {
            id: Some("subscribers".to_owned()),
            name: "Подписчики".to_owned(),
            kind: polygram_core::MetricKind::Number,
            unit: "чел.".to_owned(),
            api: None,
        });
        original.apply_cmd(Command::AddMetricEntry {
            object: "process".to_owned(),
            dir: Direction::Result,
            id: Some("subscribers".to_owned()),
            metric_def: "subscribers".to_owned(),
            name: "Подписчики".to_owned(),
            value: polygram_core::MetricValue::Number(42.0),
            required: polygram_core::MetricValue::Null,
            max: None,
            fact: polygram_core::MetricValue::Null,
        });
        original.canvas.camera.zoom = 1.75;
        original.canvas.camera.offset = egui::vec2(120.0, -40.0);
        original.selected_objects = vec!["process".to_owned()];
        original.voice.set_mode(VoiceMode::Local);
        original.voice.set_node_type_model(
            crate::app::sidebar::model::SidebarTargetKind::Process,
            "litellm:process-default".to_owned(),
        );
        original.sidebar.set_node_config(
            "process",
            crate::app::sidebar::state::NodeAgentConfig {
                entity: crate::app::sidebar::state::NodeEntityKind::Human,
                model: "gemini:node-own".to_owned(),
                ..Default::default()
            },
        );
        original.window = NativeWindowSnapshot {
            position: Some([-180.0, 64.0]),
            size: [1510.0, 920.0],
            maximized: true,
        };
        // Прежние версии требуют эти поля, а файлы от них приходят с открытым окном.
        let mut file = serde_json::to_value(WorkspaceSnapshot::capture(&original))
            .expect("serialize workspace");
        assert_eq!(file["view"]["show_metrics_screen"], false);
        assert!(file["view"]["metrics_target_object"].is_null());
        for key in [
            "metrics_tab_chat",
            "request_section_open",
            "result_section_open",
        ] {
            assert_eq!(file["view"][key], false);
        }
        file["view"]["show_metrics_screen"] = true.into();
        file["view"]["metrics_target_object"] = "process".into();
        let snapshot: WorkspaceSnapshot =
            serde_json::from_value(file).expect("read previous version file");
        drop(original);

        let mut restored = PolygramApp::new();
        restored.persistence.path = path.clone();
        restored.engine = Engine::new();
        restored.sources = SourcesState::new();
        restore(&mut restored, snapshot).expect("restore workspace");
        let (_, entry) = restored
            .engine
            .find_entry("process", "subscribers")
            .expect("restored metric");
        assert_eq!(
            restored.engine.values().value[entry.idx()],
            polygram_core::MetricValue::Number(42.0)
        );
        assert_eq!(restored.canvas.camera.zoom, 1.75);
        assert_eq!(restored.canvas.camera.offset, egui::vec2(120.0, -40.0));
        assert_eq!(restored.selected_objects, vec!["process".to_owned()]);
        assert_eq!(restored.voice.mode(), VoiceMode::Local);
        assert_eq!(
            restored
                .voice
                .node_type_model(crate::app::sidebar::model::SidebarTargetKind::Process),
            "litellm:process-default"
        );
        let node_config = restored.sidebar.node_config("process");
        assert_eq!(
            node_config.entity,
            crate::app::sidebar::state::NodeEntityKind::Human
        );
        assert_eq!(node_config.model, "gemini:node-own");
        assert_eq!(
            restored.window,
            NativeWindowSnapshot {
                position: Some([-180.0, 64.0]),
                size: [1510.0, 920.0],
                maximized: true,
            }
        );
        drop(restored);
        std::fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn legacy_sidebar_descriptions_migrate_into_engine_once() {
        let directory = std::env::temp_dir().join(format!(
            "polygram_description_migration_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create migration directory");
        let path = directory.join(WORKSPACE_FILE);
        let mut original = PolygramApp::new();
        original.persistence.path = path.clone();
        original.engine = Engine::new();
        original.sources = SourcesState::new();
        original.apply_cmd(Command::AddObject {
            id: Some("process".to_owned()),
            name: "Процесс".to_owned(),
            kind: polygram_core::NodeKind::Process,
            author: None,
            at: Some([0, 0]),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        });
        let mut snapshot = WorkspaceSnapshot::capture(&original);
        snapshot
            .view
            .sidebar
            .descriptions
            .insert("process".to_owned(), "  Каноническое описание  ".to_owned());
        snapshot
            .view
            .sidebar
            .descriptions
            .insert("missing".to_owned(), "Не мигрировать".to_owned());
        drop(original);

        let mut restored = PolygramApp::new();
        restored.persistence.path = path.clone();
        restored.engine = Engine::new();
        restored.sources = SourcesState::new();
        restore(&mut restored, snapshot).expect("restore legacy descriptions");
        let geometry = restored.engine.geometry();
        let process = geometry
            .objects
            .iter()
            .find(|object| object.id == "process")
            .unwrap();
        assert_eq!(process.description, "Каноническое описание");
        assert!(WorkspaceSnapshot::capture(&restored)
            .view
            .sidebar
            .descriptions
            .is_empty());
        let journal_len = restored.engine.command_journal().len();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read migrated workspace"))
                .expect("decode migrated workspace");
        assert!(saved["view"]["sidebar"].get("descriptions").is_none());

        let snapshot = WorkspaceSnapshot::capture(&restored);
        let mut second = PolygramApp::new();
        second.persistence.path = path.clone();
        second.engine = Engine::new();
        second.sources = SourcesState::new();
        restore(&mut second, snapshot).expect("restore migrated descriptions again");
        assert_eq!(second.engine.command_journal().len(), journal_len);
        drop(restored);
        drop(second);
        std::fs::remove_dir_all(directory).expect("remove migration directory");
    }

    #[test]
    fn missing_voice_mode_defaults_to_gemini_and_serializes_last_choice() {
        let mut old_json = serde_json::to_value(ViewSnapshot::default()).expect("view json");
        old_json
            .as_object_mut()
            .expect("view object")
            .remove("voice_mode");
        let old_view: ViewSnapshot = serde_json::from_value(old_json).expect("old view");
        assert_eq!(old_view.voice_mode, VoiceMode::GeminiLive);

        let local_view = ViewSnapshot {
            voice_mode: VoiceMode::Local,
            ..ViewSnapshot::default()
        };
        let json = serde_json::to_string(&local_view).expect("serialize local mode");
        assert!(json.contains("\"voice_mode\":\"local\""));
        let restored: ViewSnapshot = serde_json::from_str(&json).expect("restore local mode");
        assert_eq!(restored.voice_mode, VoiceMode::Local);
        assert!(!json.contains("GEMINI_API_KEY"));
    }

    #[test]
    fn missing_native_window_uses_default_and_invalid_geometry_is_sanitized() {
        let mut old_json = serde_json::to_value(ViewSnapshot::default()).expect("view json");
        old_json
            .as_object_mut()
            .expect("view object")
            .remove("native_window");
        let old_view: ViewSnapshot = serde_json::from_value(old_json).expect("old view");
        assert_eq!(old_view.native_window, NativeWindowSnapshot::default());

        let restored = NativeWindowSnapshot {
            position: Some([f32::NAN, 40.0]),
            size: [0.0, f32::INFINITY],
            maximized: true,
        }
        .sanitized();
        assert_eq!(
            restored,
            NativeWindowSnapshot {
                maximized: true,
                ..NativeWindowSnapshot::default()
            }
        );
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let directory =
            std::env::temp_dir().join(format!("polygram_version_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create test directory");
        let path = directory.join(WORKSPACE_FILE);
        let mut snapshot = snapshot(1.0);
        snapshot.schema_version = SCHEMA_VERSION + 1;
        let data = serde_json::to_vec(&snapshot).expect("serialize snapshot");
        std::fs::write(&path, data).expect("write snapshot");
        assert!(read_snapshot(&path).is_err());
        std::fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn legacy_chat_is_backed_up_before_it_becomes_sessions() {
        let (mut app, directory) = crate::app::test_support::test_app("sessions_migration");
        app.sidebar.append_message_once(
            "agent-poly",
            crate::app::sidebar::state::MessageRole::Agent,
            "Старое".to_owned(),
            "old".to_owned(),
        );
        app.sidebar.sessions.clear();
        for message in app.sidebar.chats.get_mut("agent-poly").unwrap() {
            message.session_id = None;
        }
        save_now_result(&mut app).unwrap();
        let path = app.persistence.path.clone();
        let mut backups = BackupStore::in_root(&directory.join("migration"), &path);
        let snapshot = read_snapshot(&path).unwrap();
        backup_before_migration(&path, &mut backups, &snapshot);
        let copies = backups.list();
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].kind, BackupKind::BeforeMigration);
        assert!(read_snapshot(&copies[0].path)
            .unwrap()
            .view
            .sidebar
            .needs_session_migration());

        restore(&mut app, snapshot).unwrap();
        let saved = read_snapshot(&path).unwrap();
        assert!(!saved.view.sidebar.needs_session_migration());
        assert_eq!(saved.view.sidebar.chats["agent-poly"][0].text, "Старое");
        backup_before_migration(&path, &mut backups, &saved);
        assert_eq!(backups.list().len(), 1, "повторной копии нет");
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// Автосохранение пишет карту в стороне, а тот, кому нужен файл, дожидается его целиком.
    #[test]
    fn autosave_writes_behind_and_the_file_is_whole_when_asked_for() {
        let (mut app, directory) = crate::app::test_support::test_app("autosave_behind");
        let long_ago = Instant::now() - Duration::from_secs(1);
        let mut save = |app: &mut PolygramApp| {
            app.persistence.last_check = long_ago;
            autosave(app);
            app.persistence.saves()
        };
        app.apply_cmd(Command::AddMetricDef {
            id: Some("m".to_owned()),
            name: "Заявки".to_owned(),
            kind: polygram_core::types::MetricKind::Number,
            unit: String::new(),
            api: None,
        });
        let first = save(&mut app);
        let saved = read_snapshot(&map_file(&app)).unwrap();
        assert!(
            saved.commands.len() == app.engine.command_journal().len()
                && !saved.commands.is_empty()
        );
        app.canvas.camera.offset.x += 10.0;
        assert_eq!(save(&mut app), first, "камера общую карту не меняет");
        assert_eq!(
            read_snapshot(&map_file(&app)).unwrap().camera.offset[0],
            app.canvas.camera.offset.x,
            "но сохраняется"
        );
        // Обычное сохранение после фонового не теряет последнее.
        app.canvas.camera.offset.x += 10.0;
        save(&mut app);
        app.canvas.camera.offset.x += 10.0;
        save_now_result(&mut app).unwrap();
        assert_eq!(
            read_snapshot(&map_file(&app)).unwrap().camera.offset[0],
            app.canvas.camera.offset.x
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

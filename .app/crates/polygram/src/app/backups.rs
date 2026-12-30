//! Версионные резервные копии рабочего файла.
//!
//! Копии лежат вне репозитория (по умолчанию `%USERPROFILE%\Polygram\Резервные копии`),
//! в отдельной папке для каждого рабочего файла, и чистятся ротацией.
//! Решение описано в `docs/DECISIONS/ADR-006-versioned-workspace-backups.md`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate, NaiveDateTime};

/// Переменная среды, переопределяющая корневую папку копий.
pub const BACKUP_DIR_ENV: &str = "POLYGRAM_BACKUP_DIR";
/// Не чаще одной копии «перед сохранением» за этот интервал.
const SAVE_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// Если новая версия файла меньше этой доли текущей, копия делается сразу.
const SHRINK_RATIO: f64 = 0.8;
/// Сколько дней хранится последняя копия каждого дня.
const DAILY_DAYS: i64 = 90;
const STAMP_FORMAT: &str = "%Y-%m-%d_%H-%M-%S";
const ORIGIN_FILE: &str = "источник.txt";

/// Повод, по которому сделана копия.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupKind {
    /// Запуск приложения: состояние до первого изменения.
    Startup,
    /// Предыдущая версия файла перед перезаписью.
    BeforeSave,
    /// Копия по просьбе человека или агента.
    Manual,
    /// Текущее состояние перед восстановлением другой копии.
    BeforeRestore,
    /// Состояние перед миграцией формата.
    BeforeMigration,
    /// Состояние перед установкой новой версии.
    BeforeUpdate,
}

impl BackupKind {
    const ALL: [BackupKind; 6] = [
        BackupKind::Startup,
        BackupKind::BeforeSave,
        BackupKind::Manual,
        BackupKind::BeforeRestore,
        BackupKind::BeforeMigration,
        BackupKind::BeforeUpdate,
    ];

    /// Короткое имя в названии файла.
    pub fn slug(self) -> &'static str {
        match self {
            BackupKind::Startup => "start",
            BackupKind::BeforeSave => "save",
            BackupKind::Manual => "manual",
            BackupKind::BeforeRestore => "pre-restore",
            BackupKind::BeforeMigration => "pre-migration",
            BackupKind::BeforeUpdate => "pre-update",
        }
    }

    /// Подпись для человека.
    pub fn label(self) -> &'static str {
        match self {
            BackupKind::Startup => "При запуске",
            BackupKind::BeforeSave => "Перед сохранением",
            BackupKind::Manual => "Вручную",
            BackupKind::BeforeRestore => "Перед восстановлением",
            BackupKind::BeforeMigration => "Перед миграцией",
            BackupKind::BeforeUpdate => "Перед обновлением",
        }
    }

    /// Сколько последних копий этого вида хранится; `None` — все.
    fn keep(self) -> Option<usize> {
        match self {
            BackupKind::Startup => Some(50),
            BackupKind::BeforeSave => Some(200),
            BackupKind::Manual => None,
            BackupKind::BeforeRestore => Some(50),
            BackupKind::BeforeMigration => Some(50),
            BackupKind::BeforeUpdate => Some(50),
        }
    }

    fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.slug() == slug)
    }
}

/// Одна копия на диске.
#[derive(Clone, Debug, PartialEq)]
pub struct BackupEntry {
    /// Полный путь к файлу копии.
    pub path: PathBuf,
    /// Повод копии.
    pub kind: BackupKind,
    /// Локальное время создания (из имени файла).
    pub created: NaiveDateTime,
    /// Размер в байтах.
    pub size: u64,
}

impl BackupEntry {
    /// Разбирает имя вида `2026-12-21_20-56-33_123_save.json`.
    fn parse(path: PathBuf, size: u64) -> Option<Self> {
        if path.extension()? != "json" {
            return None;
        }
        let name = path.file_stem()?.to_str()?.to_owned();
        let stamp = name.get(..19)?;
        let rest = name.get(19..)?.strip_prefix('_')?;
        let (millis, slug) = rest.split_once('_')?;
        let millis: i64 = millis.parse().ok()?;
        let created = NaiveDateTime::parse_from_str(stamp, STAMP_FORMAT).ok()?
            + chrono::Duration::milliseconds(millis);
        Some(Self {
            kind: BackupKind::from_slug(slug)?,
            path,
            created,
            size,
        })
    }
}

/// Папка версионных копий одного рабочего файла.
#[derive(Clone, Debug)]
pub struct BackupStore {
    dir: PathBuf,
    last_save_backup: Option<Instant>,
    last_error: Option<String>,
}

impl BackupStore {
    /// Хранилище для рабочего файла в корне по умолчанию.
    pub fn for_workspace(workspace: &Path) -> Self {
        Self::in_root(&default_root(), workspace)
    }

    /// Хранилище для рабочего файла в заданном корне.
    pub fn in_root(root: &Path, workspace: &Path) -> Self {
        Self {
            dir: root.join(workspace_key(workspace)),
            last_save_backup: None,
            last_error: None,
        }
    }

    /// Папка с копиями.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Последняя ошибка копирования, если была.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Копирует текущий рабочий файл. Повторы содержимого при запуске и
    /// перед сохранением пропускаются. Возвращает путь новой копии.
    pub fn capture(
        &mut self,
        workspace: &Path,
        kind: BackupKind,
    ) -> Result<Option<PathBuf>, String> {
        let result = self.capture_inner(workspace, kind, Local::now().naive_local());
        match &result {
            Ok(_) => self.last_error = None,
            Err(error) => self.last_error = Some(error.clone()),
        }
        result
    }

    fn capture_inner(
        &mut self,
        workspace: &Path,
        kind: BackupKind,
        now: NaiveDateTime,
    ) -> Result<Option<PathBuf>, String> {
        if !workspace.exists() {
            return Ok(None);
        }
        let data = std::fs::read(workspace)
            .map_err(|error| format!("не удалось прочитать рабочий файл: {error}"))?;
        // Заметки лежат отдельными файлами, а в копии карты они нужны целиком.
        let data = super::sidebar::note_files::whole_map(data);
        if matches!(kind, BackupKind::Startup | BackupKind::BeforeSave) && self.latest_equals(&data)
        {
            return Ok(None);
        }
        std::fs::create_dir_all(&self.dir)
            .map_err(|error| format!("не удалось создать папку копий: {error}"))?;
        let origin = self.dir.join(ORIGIN_FILE);
        if !origin.exists() {
            let absolute =
                std::path::absolute(workspace).unwrap_or_else(|_| workspace.to_path_buf());
            let _ = std::fs::write(&origin, absolute.to_string_lossy().as_bytes());
        }
        let target = self.next_path(kind, now);
        let partial = target.with_extension("partial");
        std::fs::write(&partial, &data)
            .map_err(|error| format!("не удалось записать копию: {error}"))?;
        std::fs::rename(&partial, &target)
            .map_err(|error| format!("не удалось завершить копию: {error}"))?;
        self.rotate_at(now);
        Ok(Some(target))
    }

    /// Копия предыдущей версии перед перезаписью: не чаще раза в 5 минут,
    /// но сразу, если новая версия заметно меньше текущей.
    /// Ошибка копирования не мешает сохранению и запоминается.
    pub fn before_save(&mut self, workspace: &Path, new_len: Option<usize>) -> Option<PathBuf> {
        let current_len = std::fs::metadata(workspace).ok()?.len();
        let shrinking =
            new_len.is_some_and(|new_len| (new_len as f64) < current_len as f64 * SHRINK_RATIO);
        let due = self
            .last_save_backup
            .map_or(true, |time| time.elapsed() >= SAVE_INTERVAL);
        if !shrinking && !due {
            return None;
        }
        match self.capture(workspace, BackupKind::BeforeSave) {
            Ok(path) => {
                self.last_save_backup = Some(Instant::now());
                path
            }
            Err(error) => {
                eprintln!("Резервная копия перед сохранением не создана: {error}");
                None
            }
        }
    }

    /// Все копии, новые первыми.
    pub fn list(&self) -> Vec<BackupEntry> {
        let Ok(read) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut entries: Vec<BackupEntry> = read
            .filter_map(Result::ok)
            .filter_map(|item| {
                let size = item.metadata().ok()?.len();
                BackupEntry::parse(item.path(), size)
            })
            .collect();
        entries.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.path.cmp(&a.path)));
        entries
    }

    fn latest_equals(&self, data: &[u8]) -> bool {
        self.list().first().is_some_and(|latest| {
            latest.size == data.len() as u64
                && std::fs::read(&latest.path).is_ok_and(|bytes| bytes == data)
        })
    }

    fn next_path(&self, kind: BackupKind, now: NaiveDateTime) -> PathBuf {
        let stamp = now.format(STAMP_FORMAT);
        let mut millis = now.and_utc().timestamp_subsec_millis();
        loop {
            let path = self
                .dir
                .join(format!("{stamp}_{millis:03}_{}.json", kind.slug()));
            if !path.exists() {
                return path;
            }
            millis += 1;
        }
    }

    /// Оставляет последние копии каждого вида и последнюю копию каждого дня
    /// за `DAILY_DAYS` дней; остальное удаляет.
    fn rotate_at(&self, now: NaiveDateTime) {
        let entries = self.list();
        let mut keep = vec![false; entries.len()];
        for kind in BackupKind::ALL {
            let limit = kind.keep().unwrap_or(usize::MAX);
            entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.kind == kind)
                .take(limit)
                .for_each(|(index, _)| keep[index] = true);
        }
        let oldest_day = now.date() - chrono::Duration::days(DAILY_DAYS);
        let mut seen_days: Vec<NaiveDate> = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            let day = entry.created.date();
            if day >= oldest_day && !seen_days.contains(&day) {
                seen_days.push(day);
                keep[index] = true;
            }
        }
        for (entry, keep) in entries.iter().zip(keep) {
            if !keep {
                let _ = std::fs::remove_file(&entry.path);
            }
        }
    }
}

fn default_root() -> PathBuf {
    if let Some(dir) = std::env::var_os(BACKUP_DIR_ENV) {
        return PathBuf::from(dir);
    }
    if cfg!(test) {
        return std::env::temp_dir().join("polygram_test_backups");
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Polygram").join("Резервные копии")
}

/// Имя папки: имя файла и хеш полного пути, чтобы тестовые рабочие файлы
/// (`POLYGRAM_WORKSPACE_PATH`) не смешивались с боевой картой.
fn workspace_key(workspace: &Path) -> String {
    let absolute = std::path::absolute(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let text = absolute.to_string_lossy().to_lowercase();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let stem: String = workspace
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("workspace")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{stem}-{:08x}", hash as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("polygram_backups_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    #[test]
    fn capture_copies_file_and_lists_it_with_kind_and_time() {
        let dir = temp("capture");
        let workspace = dir.join("polygram.workspace.json");
        std::fs::write(&workspace, b"{\"map\":1}").unwrap();
        let mut store = BackupStore::in_root(&dir.join("backups"), &workspace);

        let path = store
            .capture_inner(&workspace, BackupKind::Manual, at("2026-12-21 20:56:33"))
            .unwrap()
            .unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"{\"map\":1}");
        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, BackupKind::Manual);
        assert_eq!(list[0].created, at("2026-12-21 20:56:33"));
        assert!(store.dir().join(ORIGIN_FILE).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_workspace_creates_nothing() {
        let dir = temp("missing");
        let workspace = dir.join("none.json");
        let mut store = BackupStore::in_root(&dir.join("backups"), &workspace);
        assert_eq!(
            store.capture(&workspace, BackupKind::Startup).unwrap(),
            None
        );
        assert!(store.list().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unchanged_content_is_not_copied_twice_on_startup() {
        let dir = temp("dedupe");
        let workspace = dir.join("w.json");
        std::fs::write(&workspace, b"same").unwrap();
        let mut store = BackupStore::in_root(&dir.join("backups"), &workspace);
        assert!(store
            .capture(&workspace, BackupKind::Startup)
            .unwrap()
            .is_some());
        assert!(store
            .capture(&workspace, BackupKind::Startup)
            .unwrap()
            .is_none());
        std::fs::write(&workspace, b"changed").unwrap();
        assert!(store
            .capture(&workspace, BackupKind::Startup)
            .unwrap()
            .is_some());
        // Ручная копия делается всегда.
        assert!(store
            .capture(&workspace, BackupKind::Manual)
            .unwrap()
            .is_some());
        assert_eq!(store.list().len(), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn before_save_is_throttled_but_forced_when_file_shrinks() {
        let dir = temp("throttle");
        let workspace = dir.join("w.json");
        std::fs::write(&workspace, vec![b'a'; 1000]).unwrap();
        let mut store = BackupStore::in_root(&dir.join("backups"), &workspace);

        assert!(
            store.before_save(&workspace, Some(1000)).is_some(),
            "первая копия"
        );
        std::fs::write(&workspace, vec![b'b'; 1000]).unwrap();
        assert!(
            store.before_save(&workspace, Some(1000)).is_none(),
            "в пределах 5 минут"
        );
        assert!(
            store.before_save(&workspace, Some(500)).is_some(),
            "резкое уменьшение карты копируется сразу"
        );
        assert_eq!(store.list().len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rotation_keeps_recent_per_kind_and_one_per_day() {
        let dir = temp("rotate");
        let workspace = dir.join("w.json");
        let store = BackupStore::in_root(&dir.join("backups"), &workspace);
        std::fs::create_dir_all(store.dir()).unwrap();
        // 60 запусков в один день (лимит 50) и по одной копии в старые дни.
        for minute in 0..60 {
            let name = format!("2026-12-21_10-{:02}-00_000_start.json", minute);
            std::fs::write(store.dir().join(name), b"x").unwrap();
        }
        std::fs::write(store.dir().join("2026-12-01_09-00-00_000_start.json"), b"x").unwrap();
        std::fs::write(store.dir().join("2026-01-01_09-00-00_000_start.json"), b"x").unwrap();
        std::fs::write(
            store.dir().join("2025-01-01_09-00-00_000_manual.json"),
            b"x",
        )
        .unwrap();

        store.rotate_at(at("2026-12-21 12:00:00"));

        let names: Vec<String> = store
            .list()
            .iter()
            .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names.iter().filter(|n| n.starts_with("2026-12-21")).count(),
            50
        );
        assert!(names.contains(&"2026-12-21_10-59-00_000_start.json".to_owned()));
        assert!(!names.contains(&"2026-12-21_10-00-00_000_start.json".to_owned()));
        assert!(
            names.contains(&"2026-12-01_09-00-00_000_start.json".to_owned()),
            "копия дня"
        );
        assert!(
            !names.contains(&"2026-01-01_09-00-00_000_start.json".to_owned()),
            "старше 90 дней"
        );
        assert!(
            names.contains(&"2025-01-01_09-00-00_000_manual.json".to_owned()),
            "ручные не удаляются"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unrelated_files_are_ignored() {
        let dir = temp("ignore");
        let workspace = dir.join("w.json");
        let store = BackupStore::in_root(&dir.join("backups"), &workspace);
        std::fs::create_dir_all(store.dir()).unwrap();
        std::fs::write(store.dir().join("notes.json"), b"x").unwrap();
        std::fs::write(
            store.dir().join("2026-12-21_10-00-00_000_save.partial"),
            b"x",
        )
        .unwrap();
        assert!(store.list().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn different_workspaces_get_different_folders() {
        let a = workspace_key(Path::new("C:/Dev/Polygram/.app/polygram.workspace.json"));
        let b = workspace_key(Path::new("C:/Temp/test/polygram.workspace.json"));
        assert_ne!(a, b);
        assert!(a.starts_with("polygram.workspace-"));
        assert_eq!(
            a,
            workspace_key(Path::new("C:/Dev/Polygram/.app/polygram.workspace.json"))
        );
    }
}

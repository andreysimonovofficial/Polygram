//! Заметки на диске: обычные файлы `.md`, прежние версии каждой и удалённые.
//!
//! Решение описано в `docs/DECISIONS/ADR-026-note-files-and-versions.md`.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{mpsc::{Receiver, TryRecvError}, Arc},
    time::{Duration, Instant, SystemTime},
};

use chrono::{DateTime, Local, NaiveDateTime};

use super::notes::{clean_title, Note, NoteMap, MAX_NOTE};
use crate::app::id::unique_id;

/// Папка вложений внутри папки заметок: Obsidian находит их сам.
pub const ATTACHMENTS: &str = "Вложения";
const VERSIONS: &str = "Версии заметок";
const CURRENT: &str = "нынешняя.md";
const DELETED: &str = "удалена.json";
const STAMP: &str = "%Y-%m-%d_%H-%M-%S_%3f";
/// Чаще этого версии при наборе не появляются.
const VERSION_EVERY: chrono::Duration = chrono::Duration::minutes(10);
/// Из версий старше этого срока остаётся одна за день, и она хранится всегда.
const ALL_VERSIONS_DAYS: i64 = 30;
/// Исчезла заметная часть текста: версия нужна сразу.
const LOST: usize = 200;
const RETRY: Duration = Duration::from_secs(30);
const SCAN_EVERY: Duration = Duration::from_secs(3);

/// Папка с заметками для человека: рядом с картой, а у установленной программы рядом с папкой «Данные».
pub fn root_for(map: &Path) -> PathBuf {
    let map = std::path::absolute(map).unwrap_or_else(|_| map.to_path_buf());
    let folder = map.parent().unwrap_or(Path::new(""));
    let home = if folder.file_name().is_some_and(|name| name == "Данные") { folder.parent().unwrap_or(folder) } else { folder };
    home.join("Заметки")
}

/// Имя, которое Windows разрешает файлу или папке.
pub(crate) fn file_name(text: &str) -> String {
    let clean: String = text.chars().map(|sign| if sign.is_control() || "\\/:*?\"<>|".contains(sign) { ' ' } else { sign }).collect();
    let short: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
    let short = short.trim_matches(['.', ' ']).to_owned();
    let stem = short.split('.').next().unwrap_or_default().to_uppercase();
    let numbered = |prefix: &str| stem.strip_prefix(prefix).is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit());
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT");
    if short.is_empty() { "Без названия".to_owned() } else if reserved { format!("{short}_") } else { short }
}

fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let partial = path.with_file_name(format!(".{}.tmp", unique_id("note")));
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&partial);
    })
}

fn read_text(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > MAX_NOTE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').replace("\r\n", "\n"))
}

type Stamp = (SystemTime, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    let data = std::fs::metadata(path).ok()?;
    Some((data.modified().ok()?, data.len()))
}

/// Прежние версии заметок и удалённые заметки.
#[derive(Clone, Debug, Default)]
pub struct Vault(PathBuf);

#[derive(Clone, Debug)]
pub struct Version {
    pub time: NaiveDateTime,
    path: PathBuf,
}

impl Version {
    pub fn text(&self) -> String {
        read_text(&self.path).unwrap_or_default()
    }
}

impl Vault {
    /// `backups` — папка резервных копий этой карты.
    pub fn new(backups: &Path) -> Self {
        Self(backups.join(VERSIONS))
    }

    fn folder(&self, id: &str) -> PathBuf {
        // Номер заметки приходит и с другого компьютера: путём он быть не может.
        let plain = !id.is_empty() && id.len() <= 100 && id.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"_-".contains(&sign));
        if plain { self.0.join(id) } else { self.0.join(crate::app::shared_map::hash(&serde_json::json!(id))) }
    }

    pub fn versions(&self, id: &str) -> Vec<Version> {
        let files = std::fs::read_dir(self.folder(id)).into_iter().flatten().filter_map(Result::ok);
        let mut versions: Vec<Version> = files
            .filter_map(|file| {
                let path = file.path();
                let time = NaiveDateTime::parse_from_str(path.file_stem()?.to_str()?, STAMP).ok()?;
                Some(Version { time, path })
            })
            .collect();
        versions.sort_by(|one, other| other.time.cmp(&one.time));
        versions
    }

    fn current(&self, id: &str) -> Option<String> {
        read_text(&self.folder(id).join(CURRENT))
    }

    /// Запоминает новый текст. Прежний становится версией: при `whole` сразу, при наборе не чаще раза в десять минут.
    fn keep(&self, id: &str, text: &str, whole: bool) -> std::io::Result<()> {
        let (folder, now) = (self.folder(id), Local::now().naive_local());
        let current = folder.join(CURRENT);
        if let Some(before) = self.current(id) {
            if before == text {
                return Ok(());
            }
            let lost = before.chars().count().saturating_sub(text.chars().count()) >= LOST;
            let versions = self.versions(id);
            let due = versions.first().is_none_or(|last| now - last.time >= VERSION_EVERY);
            if !before.trim().is_empty() && (whole || lost || due) {
                let saved = stamp(&current).map_or(now, |(time, _)| DateTime::<Local>::from(time).naive_local());
                let mut time = saved;
                while folder.join(format!("{}.md", time.format(STAMP))).exists() {
                    time += chrono::Duration::milliseconds(1);
                }
                write_whole(&folder.join(format!("{}.md", time.format(STAMP))), &before)?;
                prune(versions, now);
            }
        }
        write_whole(&current, text)
    }

    /// Текст, который иначе потерялся бы: например, его меняли в Блокноте одновременно с Polygram.
    fn rescue(&self, id: &str, text: &str) -> std::io::Result<()> {
        if text.trim().is_empty() || self.versions(id).first().is_some_and(|last| last.text() == text) {
            return Ok(());
        }
        let mut time = Local::now().naive_local();
        while self.folder(id).join(format!("{}.md", time.format(STAMP))).exists() {
            time += chrono::Duration::milliseconds(1);
        }
        write_whole(&self.folder(id).join(format!("{}.md", time.format(STAMP))), text)
    }

    fn bury(&self, id: &str, note: &Note) -> std::io::Result<()> {
        let record = serde_json::json!({ "id": id, "deleted": Local::now().naive_local(), "note": note });
        write_whole(&self.folder(id).join(DELETED), &record.to_string())
    }

    /// Удалённые заметки, последние сначала.
    pub fn deleted(&self) -> Vec<Deleted> {
        let folders = std::fs::read_dir(&self.0).into_iter().flatten().filter_map(Result::ok);
        let mut deleted: Vec<Deleted> =
            folders.filter_map(|folder| serde_json::from_slice(&std::fs::read(folder.path().join(DELETED)).ok()?).ok()).collect();
        deleted.sort_by(|one, other| other.deleted.cmp(&one.deleted));
        deleted
    }

    fn unbury(&self, id: &str) {
        let _ = std::fs::remove_file(self.folder(id).join(DELETED));
    }
}

/// Удалённая заметка целиком.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Deleted {
    pub id: String,
    pub deleted: NaiveDateTime,
    pub note: Note,
}

fn prune(versions: Vec<Version>, now: NaiveDateTime) {
    let mut days = HashSet::new();
    for version in versions {
        let first_of_day = days.insert(version.time.date());
        if !first_of_day && now - version.time > chrono::Duration::days(ALL_VERSIONS_DAYS) {
            let _ = std::fs::remove_file(version.path);
        }
    }
}

struct Seen {
    /// Папка существует и прочитана целиком.
    whole: bool,
    files: Vec<(String, Stamp)>,
    writes: u64,
}

fn look(root: &Path, writes: u64) -> Seen {
    let mut seen = Seen { whole: true, files: Vec::new(), writes };
    let mut folders = vec![(root.to_path_buf(), String::new())];
    while let Some((folder, place)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            seen.whole = false;
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let (name, Ok(data)) = (entry.file_name().to_string_lossy().into_owned(), entry.metadata()) else { continue };
            if name.starts_with('.') || data.file_type().is_symlink() || place.is_empty() && name == ATTACHMENTS {
                continue;
            }
            let place = if place.is_empty() { name } else { format!("{place}/{name}") };
            if data.is_dir() {
                folders.push((entry.path(), place));
            } else if place.to_lowercase().ends_with(".md") {
                if let Ok(time) = data.modified() {
                    seen.files.push((place, (time, data.len())));
                }
            }
        }
    }
    seen
}

/// Какие заметки в каких файлах лежат.
#[derive(Default)]
pub struct NoteFiles {
    root: PathBuf,
    vault: Vault,
    paths: BTreeMap<String, String>,
    stamps: HashMap<String, Stamp>,
    /// Изменённые заметки; `true` — прежний текст сразу становится версией.
    pub(super) changed: BTreeMap<String, bool>,
    pub(super) gone: Vec<(String, Arc<Note>)>,
    writes: u64,
    looking: Option<Receiver<Seen>>,
    next_look: Option<Instant>,
    attachments: Option<Receiver<()>>,
    /// После ошибки запись повторяется не сразу.
    retry: Option<Instant>,
    attachments_changed: bool,
    attachments_version: u64,
    pub(super) error: String,
}

/// Имена узлов: по ним называются папки.
pub type Names = HashMap<String, String>;

impl NoteFiles {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Всё записано, или записать пока не получается.
    pub fn stored(&self) -> bool {
        self.changed.is_empty() && self.gone.is_empty() || self.retry.is_some_and(|retry| Instant::now() < retry)
    }

    pub fn paths(&self) -> &BTreeMap<String, String> {
        &self.paths
    }

    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    pub fn path(&self, id: &str) -> Option<PathBuf> {
        self.paths.get(id).map(|path| self.root.join(path))
    }

    /// В папке вложений появился файл: его ждут копия и другие компьютеры.
    pub fn attachments_changed(&mut self) {
        self.attachments_changed = true;
        self.attachments_version += 1;
    }

    pub fn attachments_version(&self) -> u64 {
        self.attachments_version
    }

    pub fn attachment_folders(&self, beside_map: &Path) -> [PathBuf; 3] {
        let copies = self.vault.0.with_file_name(ATTACHMENTS);
        [self.root.join(ATTACHMENTS), beside_map.to_path_buf(), copies]
    }

    /// Возвращает тексты, которые карта хранит отдельными файлами. Файл, пропавший с диска, заменяет последняя версия.
    pub fn load(&mut self, items: &mut NoteMap, root: &Path, paths: BTreeMap<String, String>, map: &Path, vault: Vault) {
        *self = Self { root: root_for(map), vault, writes: self.writes + 1, ..Self::default() };
        let same = root == self.root;
        for (id, note) in items.iter_mut() {
            let path = paths.get(id).map(|path| root.join(path));
            if note.text.is_empty() {
                if let Some(path) = &path {
                    let text = read_text(path);
                    self.changed.extend(text.is_none().then(|| (id.clone(), false)));
                    let text = text.or_else(|| self.vault.current(id)).unwrap_or_default();
                    if !text.is_empty() {
                        Arc::make_mut(note).text = text;
                    }
                }
            } else {
                // Карту вернули из копии или она прежнего образца: тексты в ней главнее файлов.
                self.changed.insert(id.clone(), true);
            }
            match path {
                Some(path) if same => {
                    if !self.changed.contains_key(id) {
                        self.stamps.extend(stamp(&path).map(|stamp| (id.clone(), stamp)));
                    }
                    self.paths.insert(id.clone(), paths[id].clone());
                }
                _ => {
                    self.changed.entry(id.clone()).or_insert(false);
                }
            }
        }
        self.attachments_changed();
    }

    /// Папка и имя, под которыми заметка должна лежать.
    fn place(note: &Note, names: &Names) -> (String, String) {
        let owner = names.get(&note.owner).map(|name| file_name(name));
        let folders = note.folder.split('/').filter(|part| !part.trim().is_empty()).map(file_name);
        (owner.into_iter().chain(folders).collect::<Vec<_>>().join("/"), file_name(&note.name()))
    }

    /// Записывает изменённые заметки. То, что записать не удалось, остаётся изменённым, и его текст хранит карта.
    /// Заметка `writing` без названия ещё пишется, и её файл пока не переименовывается.
    pub fn store(&mut self, items: &NoteMap, writing: Option<&str>, names: &Names, map: &Path, vault: Vault) {
        let root = root_for(map);
        if root != self.root {
            *self = Self { root, vault, changed: std::mem::take(&mut self.changed), gone: std::mem::take(&mut self.gone), ..Self::default() };
            self.changed.extend(items.keys().map(|id| (id.clone(), false)).filter(|(id, _)| !self.changed.contains_key(id)).collect::<Vec<_>>());
        } else {
            self.vault = vault;
        }
        self.error.clear();
        for (id, note) in std::mem::take(&mut self.gone) {
            if items.contains_key(&id) {
                continue;
            }
            self.changed.remove(&id);
            if let Err(error) = self.remove(&id, &note) {
                self.error = format!("Удалённая заметка «{}» не убрана: {error}", note.title);
                self.gone.push((id, note));
            }
        }
        let mut taken: HashSet<String> = self.paths.values().map(|path| path.to_lowercase()).collect();
        for (id, note) in items {
            let (folder, name) = Self::place(note, names);
            let now = self.paths.get(id).cloned();
            if now.is_some() && writing == Some(id.as_str()) && note.untitled() {
                continue;
            }
            let plain = if folder.is_empty() { format!("{name}.md") } else { format!("{folder}/{name}.md") }.to_lowercase();
            if now.as_deref().is_some_and(|path| path.to_lowercase() == plain || fits(path, &folder, &name) && taken.contains(&plain)) {
                continue;
            }
            let path = self.free(&folder, &name, &note.text, &mut taken);
            if let Some(now) = now {
                // Свой файл переезжает вместе с правками, которых Polygram ещё не видел.
                let moved = std::fs::create_dir_all(self.root.join(&folder)).and_then(|()| std::fs::rename(self.root.join(&now), self.root.join(&path)));
                self.writes += 1;
                if moved.is_err() && self.root.join(&now).exists() {
                    self.error = format!("Файл заметки «{}» занят другой программой, название файла пока прежнее.", note.title);
                    continue;
                }
                taken.remove(&now.to_lowercase());
                self.changed.extend(moved.is_err().then(|| (id.clone(), false)));
            } else {
                self.changed.entry(id.clone()).or_insert(false);
            }
            self.paths.insert(id.clone(), path);
        }
        for (id, whole) in std::mem::take(&mut self.changed) {
            let Some(note) = items.get(&id) else { continue };
            if let Err(error) = self.write(&id, note, whole) {
                self.error = format!("Заметка «{}» не записана в файл: {error}", note.title);
                self.changed.insert(id, whole);
            }
        }
        self.retry = (!self.error.is_empty()).then(|| Instant::now() + RETRY);
    }

    fn free(&self, folder: &str, name: &str, text: &str, taken: &mut HashSet<String>) -> String {
        for number in 1.. {
            let name = if number == 1 { format!("{name}.md") } else { format!("{name} {number}.md") };
            let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            let full = self.root.join(&path);
            // Чужой файл не перезаписывается; свой прежний с тем же текстом подходит.
            if !taken.contains(&path.to_lowercase()) && (!full.exists() || read_text(&full).as_deref() == Some(text)) {
                taken.insert(path.to_lowercase());
                return path;
            }
        }
        unreachable!("номера не кончаются")
    }

    fn write(&mut self, id: &str, note: &Note, whole: bool) -> std::io::Result<()> {
        let path = self.path(id).ok_or(std::io::ErrorKind::NotFound)?;
        self.vault.unbury(id);
        let disk = if stamp(&path).is_some_and(|now| self.stamps.get(id) != Some(&now)) { read_text(&path) } else { None };
        if let Some(disk) = disk.filter(|disk| *disk != note.text && self.vault.current(id).as_ref() != Some(disk)) {
            self.vault.rescue(id, &disk)?;
        }
        self.vault.keep(id, &note.text, whole)?;
        write_whole(&path, &note.text)?;
        self.writes += 1;
        self.stamps.extend(stamp(&path).map(|stamp| (id.to_owned(), stamp)));
        Ok(())
    }

    fn remove(&mut self, id: &str, note: &Note) -> std::io::Result<()> {
        self.vault.bury(id, note)?;
        if let Some(path) = self.path(id) {
            if let Some(disk) = read_text(&path).filter(|disk| *disk != note.text) {
                self.vault.rescue(id, &disk)?;
            }
            match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
            // Пустая папка больше не нужна; непустую Windows не удалит.
            if let Some(folder) = path.parent().filter(|folder| *folder != self.root) {
                let _ = std::fs::remove_dir(folder);
            }
        }
        self.writes += 1;
        self.paths.remove(id);
        self.stamps.remove(id);
        Ok(())
    }

    /// Правки из Блокнота и Obsidian. Возвращает изменённые, переименованные и новые заметки.
    pub fn outside(&mut self, ctx: &egui::Context, items: &NoteMap, names: &Names) -> Vec<(String, Note)> {
        match self.looking.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) => return Vec::new(),
            Some(Ok(seen)) => {
                self.looking = None;
                return self.compare(&seen, items, names);
            }
            Some(Err(TryRecvError::Disconnected)) => self.looking = None,
            None => {}
        }
        if !self.root.as_os_str().is_empty() && self.next_look.is_none_or(|next| Instant::now() >= next) {
            self.next_look = Some(Instant::now() + SCAN_EVERY);
            let (root, writes, ctx) = (self.root.clone(), self.writes, ctx.clone());
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(look(&root, writes));
                ctx.request_repaint_after(SCAN_EVERY);
            });
            self.looking = Some(receiver);
        }
        Vec::new()
    }

    fn compare(&mut self, seen: &Seen, items: &NoteMap, names: &Names) -> Vec<(String, Note)> {
        // Пока папку читали, Polygram сам менял файлы.
        if seen.writes != self.writes || !seen.whole {
            return Vec::new();
        }
        let known: HashMap<String, String> = self.paths.iter().map(|(id, path)| (path.to_lowercase(), id.clone())).collect();
        let (mut result, mut fresh, mut found) = (Vec::new(), Vec::new(), HashSet::new());
        for (path, stamp) in &seen.files {
            let Some(id) = known.get(&path.to_lowercase()) else {
                fresh.push((path, stamp));
                continue;
            };
            found.insert(id.clone());
            if self.stamps.get(id) == Some(stamp) || self.changed.contains_key(id) {
                continue;
            }
            let (Some(note), Some(text)) = (items.get(id), read_text(&self.root.join(path))) else { continue };
            self.stamps.insert(id.clone(), *stamp);
            if text != note.text {
                result.push((id.clone(), Note { text, changed: stamp.0.into(), ..note.as_ref().clone() }));
            }
        }
        let mut missing: Vec<String> = self.paths.keys().filter(|id| !found.contains(*id) && items.contains_key(*id)).cloned().collect();
        for (path, stamp) in fresh {
            let Some(text) = read_text(&self.root.join(path)) else { continue };
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
            let title = clean_title(&name[..name.len() - ".md".len()]);
            let (first, rest) = folder.split_once('/').unwrap_or((folder, ""));
            let owner = names.iter().find(|(_, name)| !first.is_empty() && file_name(name).eq_ignore_ascii_case(first)).map(|(id, _)| id.clone());
            let folder = if owner.is_some() { rest } else { folder }.to_owned();
            let owner = owner.unwrap_or_else(|| super::model::USER_ROOT_ID.to_owned());
            let mut note = Note { owner, title, folder, text, changed: stamp.0.into(), place: 0 };
            // Тот же текст под другим именем: файл переименовали или перенесли.
            let renamed = missing.iter().position(|id| !note.text.is_empty() && items.get(id).is_some_and(|old| old.text == note.text));
            let id = renamed.map_or_else(|| unique_id("note"), |at| missing.swap_remove(at));
            note.place = items.get(&id).map_or(0, |old| old.place);
            self.paths.insert(id.clone(), path.clone());
            self.stamps.insert(id.clone(), *stamp);
            result.push((id, note));
        }
        // Удаляют заметку в Polygram. Просто пропавший файл появляется снова.
        self.changed.extend(missing.into_iter().map(|id| (id, false)));
        result
    }

    /// Собирает вложения в папку заметок и держит их копию. Существующие файлы не меняет.
    /// Копия — второе имя того же файла: удаление она переживает, а места не занимает. На другом диске это обычная копия.
    pub fn copy_attachments(&mut self, beside_map: &Path) {
        if self.attachments.as_ref().is_some_and(|work| matches!(work.try_recv(), Err(TryRecvError::Empty))) || !std::mem::take(&mut self.attachments_changed) {
            return;
        }
        let [main, old, copies] = self.attachment_folders(beside_map);
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for (from, to) in [(&old, &main), (&main, &copies)] {
                for file in std::fs::read_dir(from).into_iter().flatten().filter_map(Result::ok) {
                    let target = to.join(file.file_name());
                    if !file.path().is_file() || target.exists() {
                        continue;
                    }
                    let partial = to.join(format!(".{}.tmp", unique_id("file")));
                    if std::fs::create_dir_all(to).and_then(|()| std::fs::hard_link(file.path(), &target)).is_ok() {
                        continue;
                    }
                    let copied = std::fs::create_dir_all(to).and_then(|()| std::fs::copy(file.path(), &partial)).and_then(|_| std::fs::rename(&partial, &target));
                    if let Err(error) = copied {
                        let _ = std::fs::remove_file(&partial);
                        eprintln!("Копия вложения {} не сделана: {error}", file.path().display());
                    }
                }
            }
            let _ = sender.send(());
        });
        self.attachments = Some(receiver);
    }
}

/// Файл уже лежит в нужной папке под нужным именем или под ним же с номером.
fn fits(path: &str, folder: &str, name: &str) -> bool {
    let (place, file) = path.rsplit_once('/').unwrap_or(("", path));
    let stem = file.strip_suffix(".md").or_else(|| file.strip_suffix(".MD")).unwrap_or(file);
    let number = stem.strip_prefix(name).and_then(|rest| rest.strip_prefix(' '));
    place == folder && (stem == name || number.is_some_and(|number| !number.is_empty() && number.bytes().all(|sign| sign.is_ascii_digit())))
}

/// Возвращает в карту тексты, которые она хранит файлами: копия карты должна быть целой сама по себе.
pub fn whole_map(data: Vec<u8>) -> Vec<u8> {
    fn fill(data: &[u8]) -> Option<Vec<u8>> {
        let mut map: serde_json::Value = serde_json::from_slice(data).ok()?;
        let sidebar = map.get_mut("view")?.get_mut("sidebar")?;
        let root = PathBuf::from(sidebar.get("note_root")?.as_str()?);
        let paths = sidebar.get("note_files")?.as_object()?.clone();
        let notes = sidebar.get_mut("notes")?.as_object_mut()?;
        for (id, path) in &paths {
            let Some(note) = notes.get_mut(id).filter(|note| note["text"] == "") else { continue };
            if let Some(text) = path.as_str().and_then(|path| read_text(&root.join(path))) {
                note["text"] = text.into();
            }
        }
        serde_json::to_vec_pretty(&map).ok()
    }
    fill(&data).unwrap_or(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_app;
    use crate::app::{persistence, PolygramApp};
    use polygram_core::{Command, NodeKind};

    fn app_with_node(name: &str) -> (PolygramApp, PathBuf) {
        let (mut app, directory) = test_app(name);
        app.apply_cmd(Command::AddObject {
            id: Some("370".to_owned()), name: "Маркетинг: и PR".to_owned(), kind: NodeKind::Department, author: None,
            at: Some([0, 0]), parent: None, direction: None, icon: None, description: None,
        });
        (app, directory)
    }

    fn reopen(app: PolygramApp, directory: &Path) -> PolygramApp {
        let snapshot = persistence::read_snapshot(&directory.join("workspace.json")).unwrap();
        drop(app);
        let mut app = PolygramApp::new();
        app.lost_map = None;
        persistence::unfreeze(&mut app);
        persistence::set_path_for_tests(&mut app, directory.join("workspace.json"));
        persistence::restore(&mut app, snapshot).unwrap();
        app
    }

    fn text(app: &PolygramApp, id: &str) -> String {
        app.sidebar.notes.get(id).unwrap().text.clone()
    }

    fn look_now(app: &mut PolygramApp, directory: &Path) {
        let names = [("370".to_owned(), "Маркетинг: и PR".to_owned())].into();
        let notes = &mut app.sidebar.notes;
        let seen = look(&directory.join("Заметки"), notes.disk.writes);
        let items = notes.items().clone();
        for (id, note) in notes.disk.compare(&seen, &items, &names) {
            notes.set(id, Some(Arc::new(note)));
        }
        persistence::save_now_result(app).unwrap();
    }

    #[test]
    fn every_note_is_a_file_and_the_map_opens_with_its_text() {
        let (mut app, directory) = app_with_node("note_files");
        let plan = app.sidebar.notes.add("370", "План: 1/2?", "## Цель\nЗрители");
        let same = app.sidebar.notes.add("370", "план  1 2", "Другая");
        let own = app.sidebar.notes.add(super::super::model::USER_ROOT_ID, "CON", "Моя");
        persistence::save_now_result(&mut app).unwrap();
        let root = directory.join("Заметки");
        let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap();
        assert_eq!(read("Маркетинг и PR/План 1 2.md"), "## Цель\nЗрители");
        assert_eq!(read("Маркетинг и PR/план 1 2 2.md"), "Другая");
        assert_eq!(read("CON_.md"), "Моя");
        let map = std::fs::read_to_string(directory.join("workspace.json")).unwrap();
        assert!(!map.contains("Зрители"), "текст хранится только в файле");

        // Файл, пропавший, пока Polygram был закрыт, возвращается вместе с текстом.
        std::fs::remove_file(root.join("CON_.md")).unwrap();
        let mut app = reopen(app, &directory);
        assert_eq!((text(&app, &plan), text(&app, &same), text(&app, &own)), ("## Цель\nЗрители".into(), "Другая".into(), "Моя".into()));
        assert!(!app.sidebar.notes.disk.stored());
        persistence::save_now_result(&mut app).unwrap();
        assert_eq!(read("CON_.md"), "Моя");

        app.sidebar.notes.rename(&plan, "Итоги");
        persistence::save_now_result(&mut app).unwrap();
        // Имя освободилось, и вторая заметка теряет номер.
        assert_eq!(read("Маркетинг и PR/план 1 2.md"), "Другая");
        assert_eq!(read("Маркетинг и PR/Итоги.md"), "## Цель\nЗрители");
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn deleted_and_rewritten_notes_can_be_returned() {
        let (mut app, directory) = app_with_node("note_versions");
        let id = app.sidebar.notes.add("370", "Год записей", "Первый день");
        persistence::save_now_result(&mut app).unwrap();
        app.sidebar.notes.rewrite(&id, "Переписал агент".to_owned());
        persistence::save_now_result(&mut app).unwrap();
        let versions = app.sidebar.notes.disk.vault().versions(&id);
        assert_eq!(versions.iter().map(Version::text).collect::<Vec<_>>(), ["Первый день"]);
        // Набор не создаёт версию на каждую букву, но пропажу большого куска запоминает.
        app.sidebar.notes.write(&id, "а".repeat(500));
        persistence::save_now_result(&mut app).unwrap();
        assert_eq!(app.sidebar.notes.disk.vault().versions(&id).len(), 1);
        app.sidebar.notes.write(&id, String::new());
        persistence::save_now_result(&mut app).unwrap();
        assert_eq!(app.sidebar.notes.disk.vault().versions(&id)[0].text(), "а".repeat(500));

        app.sidebar.notes.write(&id, "Важное".to_owned());
        // Удаление, которое пришло с другого компьютера, обратимо так же.
        app.sidebar.notes.set(id.clone(), None);
        persistence::save_now_result(&mut app).unwrap();
        assert!(!directory.join("Заметки/Маркетинг и PR").exists());
        let mut app = reopen(app, &directory);
        let deleted = app.sidebar.notes.disk.vault().deleted();
        assert_eq!((deleted.len(), deleted[0].note.text.as_str()), (1, "Важное"));
        app.sidebar.notes.undelete(&id, deleted[0].note.clone());
        persistence::save_now_result(&mut app).unwrap();
        assert_eq!(std::fs::read_to_string(directory.join("Заметки/Маркетинг и PR/Год записей.md")).unwrap(), "Важное");
        assert!(app.sidebar.notes.disk.vault().deleted().is_empty());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn edits_from_other_programs_are_taken_and_nothing_is_overwritten_silently() {
        let (mut app, directory) = app_with_node("note_outside");
        let id = app.sidebar.notes.add("370", "План", "Было");
        persistence::save_now_result(&mut app).unwrap();
        let root = directory.join("Заметки");
        let file = root.join("Маркетинг и PR/План.md");
        std::fs::write(&file, "\u{feff}Из Блокнота\r\nвторая").unwrap();
        look_now(&mut app, &directory);
        assert_eq!(text(&app, &id), "Из Блокнота\nвторая");
        let versions = |app: &PolygramApp| app.sidebar.notes.disk.vault().versions(&id).iter().map(Version::text).collect::<Vec<_>>();
        assert_eq!(versions(&app), ["Было"]);

        // Правки в двух местах сразу: в файле остаётся последняя, вторая видна в версиях.
        std::fs::write(&file, "Из Obsidian").unwrap();
        app.sidebar.notes.write(&id, "Из Polygram".to_owned());
        persistence::save_now_result(&mut app).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Из Polygram");
        assert!(versions(&app).contains(&"Из Obsidian".to_owned()));

        std::fs::rename(&file, root.join("Новый план.md")).unwrap();
        std::fs::write(root.join("Мысль.md"), "Новая").unwrap();
        look_now(&mut app, &directory);
        assert_eq!(app.sidebar.notes.items().len(), 2);
        let note = app.sidebar.notes.get(&id).unwrap();
        assert_eq!((note.title.as_str(), note.owner.as_str()), ("Новый план", super::super::model::USER_ROOT_ID));
        // Пропавший файл не удаляет заметку.
        std::fs::remove_file(root.join("Новый план.md")).unwrap();
        look_now(&mut app, &directory);
        assert_eq!(std::fs::read_to_string(root.join("Новый план.md")).unwrap(), "Из Polygram");
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_copy_of_the_map_keeps_the_notes_of_its_day() {
        let (mut app, directory) = app_with_node("note_backup");
        let id = app.sidebar.notes.add("370", "План", "Тогда");
        let copy = persistence::backup_now(&mut app, crate::app::backups::BackupKind::Manual).unwrap().unwrap();
        app.sidebar.notes.rewrite(&id, "Сейчас".to_owned());
        persistence::save_now_result(&mut app).unwrap();
        persistence::replace_with_backup(&mut app, &copy).unwrap();
        let mut app = reopen(app, &directory);
        assert_eq!(text(&app, &id), "Тогда");
        persistence::save_now_result(&mut app).unwrap();
        assert_eq!(std::fs::read_to_string(directory.join("Заметки/Маркетинг и PR/План.md")).unwrap(), "Тогда");
        assert!(app.sidebar.notes.disk.vault().versions(&id).iter().any(|version| version.text() == "Сейчас"));
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn installed_program_keeps_notes_beside_its_data() {
        assert_eq!(root_for(Path::new("C:/Users/a/Polygram/Данные/polygram.workspace.json")), Path::new("C:/Users/a/Polygram/Заметки"));
        assert_eq!(root_for(Path::new("C:/Проверка/карта.json")), Path::new("C:/Проверка/Заметки"));
        assert!(Vault(PathBuf::from("C:/x")).folder("../../y").starts_with("C:/x"));
        assert!(!Vault(PathBuf::from("C:/x")).folder("../../y").to_string_lossy().contains(".."));
    }
}

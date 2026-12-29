//! Вложения заметок на нескольких компьютерах: все лежат на сервере, остальные забирают только открытые.
//!
//! Решение описано в `docs/DECISIONS/ADR-031-note-attachments.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::account::{background, ready};
use super::client::{Failure, Remote};
use super::map::{decode, encode, PART};
use crate::app::sidebar::notes::MAX_FILE;
use crate::app::PolygramApp;

/// Сколько имён спрашивать за раз: сообщение аккаунта не больше 1 МБ.
const NAMES: usize = 500;
/// Файла нет и на сервере или связь оборвалась: спросить снова можно позже.
const AGAIN: Duration = Duration::from_secs(60);
const UNFINISHED: &str = ".part";

enum Done {
    /// Эти файлы на сервере уже есть, а этих нет.
    Known { present: Vec<String>, missing: Vec<String> },
    Sent(String),
    Taken(String),
    Failed(Option<String>),
}

#[derive(Default)]
pub(super) struct NoteImages {
    work: Option<Receiver<Done>>,
    /// Сервер, для которого верны остальные поля.
    map: String,
    on_server: BTreeSet<String>,
    to_send: Vec<String>,
    /// Папка вложений, уже сверенная с сервером.
    checked: Option<u64>,
    /// Когда можно снова спросить файл, которого не получили.
    later: BTreeMap<String, Instant>,
    pause: Option<Instant>,
}

/// Имя файла без папок: чужой компьютер не должен писать мимо папки вложений.
fn plain(name: &str) -> Option<&str> {
    let safe = !name.is_empty() && !name.starts_with('.') && !name.ends_with(UNFINISHED) && !name.contains(['/', '\\', ':', '\0']);
    safe.then_some(name)
}

fn local_files(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok);
    let files = files.filter(|file| file.metadata().is_ok_and(|data| data.is_file() && data.len() <= MAX_FILE));
    files.filter_map(|file| file.file_name().into_string().ok()).filter(|name| plain(name).is_some()).collect()
}

fn unclear() -> Failure {
    Failure::Refused("Вложение пришло повреждённым.".to_owned())
}

fn read_part(path: &Path, part: u64) -> std::io::Result<(Vec<u8>, bool)> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let start = part.saturating_mul(PART as u64);
    file.seek(SeekFrom::Start(start))?;
    let mut data = Vec::new();
    file.take(PART as u64).read_to_end(&mut data)?;
    let last = start + data.len() as u64 >= size;
    Ok((data, last))
}

/// Дописывает часть; целый файл сразу получает своё имя. Готовый файл не заменяет.
fn write_part(folder: &Path, name: &str, part: u64, data: &[u8], last: bool) -> Result<(), String> {
    use std::io::Write as _;
    let fail = |error: std::io::Error| format!("Вложение не записано: {error}");
    let (target, partial) = (folder.join(name), folder.join(format!(".{name}{UNFINISHED}")));
    std::fs::create_dir_all(folder).map_err(fail)?;
    let have = if part == 0 { 0 } else { std::fs::metadata(&partial).map_err(fail)?.len() };
    if have != part.saturating_mul(PART as u64) || have + data.len() as u64 > MAX_FILE {
        return Err("Передача вложения прервалась.".to_owned());
    }
    let mut file = std::fs::OpenOptions::new().create(true).write(true).append(part > 0).truncate(part == 0).open(&partial).map_err(fail)?;
    file.write_all(data).map_err(fail)?;
    drop(file);
    if !last {
        return Ok(());
    }
    if target.exists() { std::fs::remove_file(&partial) } else { std::fs::rename(&partial, &target) }.map_err(fail)
}

fn ask(remote: &Remote, names: Vec<String>) -> Result<Done, Failure> {
    let answer = remote.map(json!({ "op": "map_files", "names": names }))?;
    let missing: Vec<String> = serde_json::from_value(answer["missing"].clone()).map_err(|_| unclear())?;
    let present = names.into_iter().filter(|name| !missing.contains(name)).collect();
    Ok(Done::Known { present, missing })
}

fn send(remote: &Remote, folder: &Path, name: &str) -> Result<Done, Failure> {
    for part in 0.. {
        let (data, last) = read_part(&folder.join(name), part).map_err(|error| Failure::Refused(error.to_string()))?;
        remote.map(json!({ "op": "map_file_put", "name": name, "part": part, "last": last, "data": encode(&data) }))?;
        if last {
            break;
        }
    }
    Ok(Done::Sent(name.to_owned()))
}

fn take(remote: &Remote, folder: &Path, name: &str) -> Result<Done, Failure> {
    for part in 0.. {
        let answer = remote.map(json!({ "op": "map_file_get", "name": name, "part": part }))?;
        let (data, last) = (decode(&answer["data"]).ok_or_else(unclear)?, answer["last"] == true);
        write_part(folder, name, part, &data, last).map_err(Failure::Refused)?;
        if last {
            break;
        }
    }
    Ok(Done::Taken(name.to_owned()))
}

impl PolygramApp {
    pub(crate) fn tick_note_images(&mut self, ctx: &egui::Context) {
        self.sidebar.notes.shared = self.claude.shares_map();
        let wanted = self.sidebar.notes.take_wanted();
        let state = &mut self.claude.links.images;
        if let Some(done) = ready(ctx, &mut state.work) {
            match done {
                Done::Known { present, missing } => {
                    state.on_server.extend(present);
                    state.to_send = missing;
                }
                Done::Sent(name) => {
                    state.to_send.retain(|other| *other != name);
                    state.on_server.insert(name);
                }
                Done::Taken(name) => {
                    state.on_server.insert(name);
                    ctx.request_repaint();
                }
                Done::Failed(name) => {
                    let again = Instant::now() + AGAIN;
                    match name {
                        Some(name) => { state.later.insert(name, again); }
                        None => state.pause = Some(again),
                    }
                }
            }
        }
        if state.work.is_some() || !self.claude.links.map.synced {
            return;
        }
        let map = self.claude.links.map.shared_id().to_owned();
        let Some(remote) = self.claude.links.remote().filter(|_| !map.is_empty()) else { return };
        let (folder, version): (PathBuf, u64) = (self.sidebar.notes.files.clone(), self.sidebar.notes.disk.attachments_version());
        let state = &mut self.claude.links.images;
        if state.map != map {
            *state = NoteImages { map, ..NoteImages::default() };
        }
        let now = Instant::now();
        state.later.retain(|_, time| *time > now);
        let next = wanted.into_iter().find(|name| plain(name).is_some() && !state.later.contains_key(name));
        if let Some(name) = next {
            state.work = Some(background(move || take(&remote, &folder, &name).unwrap_or(Done::Failed(Some(name)))));
            return;
        }
        if state.pause.is_some_and(|time| time > now) {
            return;
        }
        if let Some(name) = state.to_send.first().cloned() {
            state.work = Some(background(move || send(&remote, &folder, &name).unwrap_or(Done::Failed(None))));
            return;
        }
        if state.checked == Some(version) {
            return;
        }
        let mut names: Vec<String> = local_files(&folder).into_iter().filter(|name| !state.on_server.contains(name)).collect();
        if names.len() <= NAMES {
            state.checked = Some(version);
        }
        names.truncate(NAMES);
        if !names.is_empty() {
            state.work = Some(background(move || ask(&remote, names).unwrap_or(Done::Failed(None))));
        }
    }

    /// Сторона сервера.
    pub(super) fn image_command(&mut self, command: &Value) -> Result<Value, String> {
        let folder = self.sidebar.notes.files.clone();
        let name = || command["name"].as_str().and_then(plain).ok_or("Неверное имя вложения.");
        let part = command["part"].as_u64().unwrap_or_default();
        match command["op"].as_str() {
            Some("map_files") => {
                let names: Vec<String> = serde_json::from_value(command["names"].clone()).map_err(|_| "Неверный список вложений.")?;
                let missing: Vec<String> = names.into_iter().filter(|name| plain(name).is_some() && !folder.join(name).is_file()).collect();
                Ok(json!({ "missing": missing }))
            }
            Some("map_file_put") => {
                let data = decode(&command["data"]).ok_or("Часть вложения повреждена.")?;
                let last = command["last"] == true;
                write_part(&folder, name()?, part, &data, last)?;
                if last {
                    self.sidebar.notes.disk.attachments_changed();
                }
                Ok(json!({}))
            }
            _ => {
                let (data, last) = read_part(&folder.join(name()?), part).map_err(|_| "Этого вложения на сервере нет.")?;
                Ok(json!({ "data": encode(&data), "last": last }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_travels_in_parts_and_never_leaves_its_folder() {
        let root = std::env::temp_dir().join(format!("polygram_note_images_{}", std::process::id()));
        let (from, to) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&from).unwrap();
        let data: Vec<u8> = (0..PART * 2 + 7).map(|index| index as u8).collect();
        std::fs::write(from.join("фото.png"), &data).unwrap();
        for part in 0..3 {
            let (piece, last) = read_part(&from.join("фото.png"), part).unwrap();
            assert_eq!(last, part == 2);
            assert!(!to.join("фото.png").exists(), "незаконченный файл не виден");
            write_part(&to, "фото.png", part, &piece, last).unwrap();
        }
        assert_eq!(std::fs::read(to.join("фото.png")).unwrap(), data);
        assert!(write_part(&to, "фото.png", 5, b"x", true).is_err(), "оборванная передача не склеивается");
        write_part(&to, "фото.png", 0, b"x", true).unwrap();
        assert_eq!(std::fs::read(to.join("фото.png")).unwrap(), data, "готовый файл не заменяется");
        assert_eq!(local_files(&to), ["фото.png"]);
        for name in ["../карта.json", "a\\b", "C:x", ".скрытый", ""] {
            assert_eq!(plain(name), None, "{name}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

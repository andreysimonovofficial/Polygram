//! Копия папки «Заметки» на Google Диске владельца: обычные файлы в обычных папках.
//!
//! Решение описано в `docs/DECISIONS/ADR-027-google-drive-copy.md`.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::app::sidebar::note_files::{file_name, ATTACHMENTS};

const FILES: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const FOLDER: &str = "application/vnd.google-apps.folder";
/// Сюда переезжает копия удалённой заметки: с Диска она не пропадает.
const DELETED: &str = "Удалённые";
/// Ключ Диска действует час, большая первая копия продолжится в следующий раз.
const PATIENCE: Duration = Duration::from_secs(45 * 60);
const MAX_FILE: u64 = 200 * 1024 * 1024;
const SAVE_EVERY: usize = 10;

pub(super) struct Call {
    pub(super) method: &'static str,
    pub(super) url: String,
    pub(super) query: Vec<(&'static str, String)>,
    pub(super) body: Body,
}

pub(super) enum Body {
    Empty,
    Json(Value),
    Bytes(Vec<u8>),
}

pub(super) struct Reply {
    pub(super) location: Option<String>,
    pub(super) body: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Refusal {
    /// Файла или папки на Диске больше нет.
    Missing,
    Other(String),
}

impl Refusal {
    pub(super) fn text(self) -> String {
        match self {
            Self::Missing => "Папка на Google Диске не найдена.".to_owned(),
            Self::Other(text) => text,
        }
    }
}

/// Запросы к Диску с часовым ключом.
pub(super) struct Disk(Box<dyn Fn(Call) -> Result<Reply, Refusal> + Send>);

fn unclear() -> Refusal {
    Refusal::Other("Google Диск ответил непонятно.".to_owned())
}

fn refusal(status: u16, body: &str) -> Refusal {
    let has = |reason: &str| body.contains(reason);
    let text = match status {
        404 => return Refusal::Missing,
        401 => "Google Диск не принял доступ. Отключите его и подключите снова.".to_owned(),
        403 if has("storageQuotaExceeded") => "На Google Диске закончилось место.".to_owned(),
        403 if has("accessNotConfigured") || has("SERVICE_DISABLED") => {
            "Google Диск для Polygram ещё не включён.".to_owned()
        }
        403 | 429 if has("ateLimitExceeded") => {
            "Google Диск просит подождать, копия продолжится сама.".to_owned()
        }
        _ => format!("Google Диск не принял запрос, код {status}."),
    };
    Refusal::Other(text)
}

impl Disk {
    pub(super) fn new(token: String) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(20))
            .timeout(Duration::from_secs(15 * 60))
            .redirects(0)
            .build();
        Self(Box::new(move |call| {
            let mut request = agent
                .request(call.method, &call.url)
                .set("Authorization", &format!("Bearer {token}"));
            for (name, value) in &call.query {
                request = request.query(name, value);
            }
            let answer = match call.body {
                Body::Empty => request.call(),
                Body::Json(body) => request.send_json(body),
                Body::Bytes(body) => request.send_bytes(&body),
            };
            match answer {
                Ok(answer) => {
                    let location = answer.header("Location").map(str::to_owned);
                    let mut body = Vec::new();
                    answer
                        .into_reader()
                        .take(MAX_FILE + 1)
                        .read_to_end(&mut body)
                        .map_err(|_| {
                            Refusal::Other("Связь с Google Диском прервалась.".to_owned())
                        })?;
                    Ok(Reply { location, body })
                }
                Err(ureq::Error::Status(status, answer)) => {
                    Err(refusal(status, &answer.into_string().unwrap_or_default()))
                }
                Err(ureq::Error::Transport(_)) => Err(Refusal::Other(
                    "Нет связи с Google Диском. Проверьте интернет.".to_owned(),
                )),
            }
        }))
    }

    #[cfg(test)]
    pub(super) fn with(send: impl Fn(Call) -> Result<Reply, Refusal> + Send + 'static) -> Self {
        Self(Box::new(send))
    }

    fn json(
        &self,
        method: &'static str,
        url: String,
        query: Vec<(&'static str, String)>,
        body: Body,
    ) -> Result<Value, Refusal> {
        let reply = (self.0)(Call {
            method,
            url,
            query,
            body,
        })?;
        serde_json::from_slice(&reply.body).map_err(|_| unclear())
    }

    fn folder(&self, name: &str, parent: Option<&str>, kind: &str) -> Result<String, Refusal> {
        let body = json!({ "name": name, "mimeType": FOLDER, "parents": parent.map(|id| [id]), "appProperties": { "polygram": kind } });
        let made = self.json(
            "POST",
            FILES.to_owned(),
            vec![("fields", "id".to_owned())],
            Body::Json(body),
        )?;
        made["id"].as_str().map(str::to_owned).ok_or_else(unclear)
    }

    /// Папка на месте и не в корзине.
    fn alive(&self, id: &str) -> Result<bool, Refusal> {
        match self.json(
            "GET",
            format!("{FILES}/{id}"),
            vec![("fields", "trashed".to_owned())],
            Body::Empty,
        ) {
            Ok(found) => Ok(found["trashed"] != true),
            Err(Refusal::Missing) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Создаёт файл или меняет его содержание. Прежнее содержание Google хранит версией ещё 30 дней.
    fn upload(
        &self,
        known: Option<&str>,
        name: &str,
        folder: &str,
        bytes: Vec<u8>,
    ) -> Result<String, Refusal> {
        let kind = if name.to_lowercase().ends_with(".md") {
            "text/markdown"
        } else {
            "application/octet-stream"
        };
        let (method, url, about) = match known {
            Some(id) => (
                "PATCH",
                format!("{UPLOAD}/{id}"),
                json!({ "name": name, "trashed": false }),
            ),
            None => (
                "POST",
                UPLOAD.to_owned(),
                json!({ "name": name, "parents": [folder], "mimeType": kind }),
            ),
        };
        let query = vec![
            ("uploadType", "resumable".to_owned()),
            ("fields", "id".to_owned()),
        ];
        let begun = (self.0)(Call {
            method,
            url,
            query,
            body: Body::Json(about),
        })?;
        // Ключ Диска уходит только на адрес Google.
        let place = begun
            .location
            .filter(|url| url.starts_with("https://www.googleapis.com/"))
            .ok_or_else(unclear)?;
        let done = self.json("PUT", place, Vec::new(), Body::Bytes(bytes))?;
        done["id"].as_str().map(str::to_owned).ok_or_else(unclear)
    }

    fn relocate(&self, id: &str, name: &str, from: &str, to: &str) -> Result<(), Refusal> {
        let mut query = vec![("fields", "id".to_owned())];
        if from != to {
            query.extend([
                ("addParents", to.to_owned()),
                ("removeParents", from.to_owned()),
            ]);
        }
        self.json(
            "PATCH",
            format!("{FILES}/{id}"),
            query,
            Body::Json(json!({ "name": name })),
        )
        .map(|_| ())
    }

    fn list(&self, wanted: &str) -> Result<Vec<Found>, Refusal> {
        let (mut found, mut page) = (Vec::new(), String::new());
        loop {
            let mut query = vec![
                ("q", format!("{wanted} and trashed = false")),
                (
                    "fields",
                    "nextPageToken,files(id,name,mimeType,createdTime)".to_owned(),
                ),
                ("orderBy", "createdTime desc".to_owned()),
                ("pageSize", "1000".to_owned()),
            ];
            if !page.is_empty() {
                query.push(("pageToken", page));
            }
            let mut answer = self.json("GET", FILES.to_owned(), query, Body::Empty)?;
            found.extend(
                serde_json::from_value::<Vec<Found>>(answer["files"].take())
                    .map_err(|_| unclear())?,
            );
            match answer["nextPageToken"].as_str() {
                Some(next) => page = next.to_owned(),
                None => return Ok(found),
            }
        }
    }

    /// Папки заметок всех компьютеров владельца, новые сначала.
    pub(super) fn copies(&self) -> Result<Vec<Found>, Refusal> {
        self.list(&format!(
            "mimeType = '{FOLDER}' and appProperties has {{ key='polygram' and value='notes' }}"
        ))
    }

    /// Скачивает копию во временную папку. Удалённые заметки остаются на Диске.
    pub(super) fn fetch(&self, id: &str, target: &Path) -> Result<(), Refusal> {
        let failed = |error: std::io::Error| Refusal::Other(format!("Копия не записана: {error}"));
        let mut folders = vec![(id.to_owned(), target.to_path_buf(), true)];
        while let Some((id, target, root)) = folders.pop() {
            std::fs::create_dir_all(&target).map_err(failed)?;
            for found in self.list(&format!("'{id}' in parents"))? {
                // Файлы на Диске переименовывает и человек: имя не должно увести из временной папки.
                let mut path = target.join(file_name(&found.name));
                if found.kind == FOLDER {
                    if !(root && found.name == DELETED) {
                        folders.push((found.id, path, false));
                    }
                    continue;
                }
                let mut number = 2;
                while path.exists() {
                    path = target.join(file_name(&numbered(&found.name, number)));
                    number += 1;
                }
                let reply = (self.0)(Call {
                    method: "GET",
                    url: format!("{FILES}/{}", found.id),
                    query: vec![("alt", "media".to_owned())],
                    body: Body::Empty,
                });
                match reply {
                    Ok(reply) => std::fs::write(&path, reply.body).map_err(failed)?,
                    // Файл удалили, пока копия скачивалась, или это документ Google, который положил человек.
                    Err(Refusal::Missing) => {}
                    Err(_) if found.kind.starts_with("application/vnd.google-apps.") => {}
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(())
    }
}

fn numbered(name: &str, number: usize) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) => format!("{stem} {number}.{extension}"),
        None => format!("{name} {number}"),
    }
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Found {
    pub(super) id: String,
    pub(super) name: String,
    #[serde(rename = "mimeType")]
    kind: String,
}

/// Что лежит на этом компьютере: имя заметки в карте и её файл.
pub(super) struct Local {
    pub(super) root: PathBuf,
    pub(super) notes: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct Sent {
    id: String,
    path: String,
    /// Время правки и размер файла, который отправлен.
    stamp: (u128, u64),
}

/// Что уже есть на Диске. Лежит рядом с резервными копиями карты.
#[derive(Debug, Default, Deserialize, Serialize)]
pub(super) struct State {
    email: String,
    pub(super) folder: String,
    folders: BTreeMap<String, String>,
    files: BTreeMap<String, Sent>,
}

impl State {
    pub(super) fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self, path: &Path) -> Result<(), Refusal> {
        let write = || {
            std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
            let partial = path.with_extension("tmp");
            std::fs::write(&partial, serde_json::to_vec(self)?)?;
            std::fs::rename(&partial, path)
        };
        write().map_err(|error| {
            Refusal::Other(format!("Список отправленных заметок не записан: {error}"))
        })
    }

    /// Папка на Диске для места `path` внутри копии.
    fn place(&mut self, disk: &Disk, path: &str) -> Result<String, Refusal> {
        let Some((folder, _)) = path.rsplit_once('/') else {
            return Ok(self.folder.clone());
        };
        if let Some(id) = self.folders.get(folder) {
            return Ok(id.clone());
        }
        let parent = self.place(disk, folder)?;
        let id = disk.folder(
            folder.rsplit('/').next().unwrap_or(folder),
            Some(&parent),
            "folder",
        )?;
        self.folders.insert(folder.to_owned(), id.clone());
        Ok(id)
    }

    fn send(&mut self, disk: &Disk, key: &str, path: &str, full: &Path) -> Result<bool, Refusal> {
        let Ok(data) = std::fs::metadata(full) else {
            return Ok(false);
        };
        let time = data
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_millis());
        let stamp = (time, data.len());
        let sent = self.files.get(key).cloned();
        if sent
            .as_ref()
            .is_some_and(|sent| sent.path == path && sent.stamp == stamp)
            || data.len() > MAX_FILE
        {
            return Ok(false);
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        let folder = self.place(disk, path)?;
        let mut known = None;
        if let Some(sent) = &sent {
            let from = self.place(disk, &sent.path)?;
            let moved = if sent.path == path {
                Ok(())
            } else {
                disk.relocate(&sent.id, name, &from, &folder)
            };
            match moved {
                Ok(()) => known = Some(sent.id.as_str()),
                Err(Refusal::Missing) => {}
                Err(error) => return Err(error),
            }
        }
        let id = if let (Some(id), true) =
            (known, sent.as_ref().is_some_and(|sent| sent.stamp == stamp))
        {
            id.to_owned()
        } else {
            // Файл пропал или занят: попробуем в следующий раз.
            let Ok(bytes) = std::fs::read(full) else {
                return Ok(false);
            };
            match disk.upload(known, name, &folder, bytes.clone()) {
                Err(Refusal::Missing) if known.is_some() => {
                    disk.upload(None, name, &folder, bytes)?
                }
                other => other?,
            }
        };
        self.files.insert(
            key.to_owned(),
            Sent {
                id,
                path: path.to_owned(),
                stamp,
            },
        );
        Ok(true)
    }
}

fn attachments(root: &Path) -> Vec<(String, String)> {
    let files = std::fs::read_dir(root.join(ATTACHMENTS))
        .into_iter()
        .flatten()
        .filter_map(Result::ok);
    files
        .filter(|file| file.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .map(|name| format!("{ATTACHMENTS}/{name}"))
        .map(|path| (path.clone(), path))
        .collect()
}

/// Отправляет новое и изменённое. Удалённые заметки переезжают в папку «Удалённые». Возвращает папку на Диске.
pub(super) fn copy(
    disk: &Disk,
    saved: &Path,
    email: &str,
    title: &str,
    local: &Local,
) -> Result<String, Refusal> {
    let started = Instant::now();
    let mut state = State::load(saved);
    if state.email != email || state.folder.is_empty() || !disk.alive(&state.folder)? {
        state = State {
            email: email.to_owned(),
            folder: disk.folder(title, None, "notes")?,
            ..State::default()
        };
        state.save(saved)?;
    }
    let mut unsaved = 0;
    let result = (|| {
        for (key, path) in local.notes.iter().cloned().chain(attachments(&local.root)) {
            if started.elapsed() > PATIENCE {
                return Ok(());
            }
            let sent = match state.send(disk, &key, &path, &local.root.join(&path)) {
                // Папку внутри копии удалили на Диске: она создаётся заново.
                Err(Refusal::Missing) => {
                    state.folders.clear();
                    state.send(disk, &key, &path, &local.root.join(&path))?
                }
                other => other?,
            };
            unsaved += usize::from(sent);
            if unsaved >= SAVE_EVERY {
                state.save(saved)?;
                unsaved = 0;
            }
        }
        let gone: Vec<String> = state
            .files
            .keys()
            .filter(|key| !key.contains('/') && !local.notes.iter().any(|(id, _)| id == *key))
            .cloned()
            .collect();
        for key in gone {
            let sent = state.files[&key].clone();
            let (from, to) = (
                state.place(disk, &sent.path)?,
                state.place(disk, &format!("{DELETED}/x"))?,
            );
            match disk.relocate(
                &sent.id,
                sent.path.rsplit('/').next().unwrap_or_default(),
                &from,
                &to,
            ) {
                Ok(()) | Err(Refusal::Missing) => {}
                Err(error) => return Err(error),
            }
            state.files.remove(&key);
            unsaved += 1;
        }
        Ok(())
    })();
    if unsaved > 0 || result.is_err() {
        state.save(saved)?;
    }
    result.map(|()| state.folder)
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Debug, Default)]
    pub(crate) struct Item {
        name: String,
        parent: String,
        folder: bool,
        kind: String,
        bytes: Vec<u8>,
        trashed: bool,
    }

    /// Диск в памяти.
    #[derive(Clone, Default)]
    pub(crate) struct Fake(Arc<Mutex<(BTreeMap<String, Item>, usize)>>);

    impl Fake {
        pub(crate) fn disk(&self) -> Disk {
            let fake = self.clone();
            Disk::with(move |call| fake.answer(call))
        }

        fn answer(&self, call: Call) -> Result<Reply, Refusal> {
            let mut held = self.0.lock().unwrap();
            let (items, calls) = &mut *held;
            *calls += 1;
            let number = *calls;
            let query = |name: &str| {
                call.query
                    .iter()
                    .find(|(known, _)| *known == name)
                    .map(|(_, value)| value.clone())
            };
            let id = call.url.rsplit('/').next().unwrap().to_owned();
            let reply = |value: Value| {
                Ok(Reply {
                    location: None,
                    body: value.to_string().into_bytes(),
                })
            };
            match (call.method, call.body) {
                ("GET", _) if query("q").is_some() => {
                    let q = query("q").unwrap();
                    let found = items.iter().filter(|(_, item)| {
                        !item.trashed
                            && if q.starts_with('\'') {
                                q.contains(&format!("'{}' in parents", item.parent))
                            } else {
                                item.kind == "notes"
                            }
                    });
                    let files: Vec<Value> =
                        found.map(|(id, item)| json!({ "id": id, "name": item.name, "mimeType": if item.folder { FOLDER } else { "text/markdown" } })).collect();
                    reply(json!({ "files": files }))
                }
                ("GET", _) => {
                    let item = items.get(&id).ok_or(Refusal::Missing)?;
                    if query("alt").is_some() {
                        Ok(Reply {
                            location: None,
                            body: item.bytes.clone(),
                        })
                    } else {
                        reply(json!({ "trashed": item.trashed }))
                    }
                }
                ("PUT", Body::Bytes(bytes)) => {
                    items.get_mut(&id).unwrap().bytes = bytes;
                    reply(json!({ "id": id }))
                }
                (method, Body::Json(body)) => {
                    let id = if method == "PATCH" {
                        id
                    } else {
                        format!("id{number}")
                    };
                    if method == "PATCH" && !items.contains_key(&id) {
                        return Err(Refusal::Missing);
                    }
                    let parent = body["parents"][0]
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| query("addParents"));
                    if parent
                        .as_ref()
                        .is_some_and(|parent| !items.contains_key(parent))
                    {
                        return Err(Refusal::Missing);
                    }
                    let item = items.entry(id.clone()).or_default();
                    item.name = body["name"].as_str().unwrap().to_owned();
                    item.parent = parent.unwrap_or_else(|| item.parent.clone());
                    item.folder |= body["mimeType"] == FOLDER;
                    item.kind = body["appProperties"]["polygram"]
                        .as_str()
                        .map_or_else(|| item.kind.clone(), str::to_owned);
                    let location = query("uploadType")
                        .map(|_| format!("https://www.googleapis.com/session/{id}"));
                    Ok(Reply {
                        location,
                        body: json!({ "id": id }).to_string().into_bytes(),
                    })
                }
                _ => unreachable!(),
            }
        }

        /// Файлы с путями внутри своих папок.
        pub(crate) fn tree(&self) -> BTreeMap<String, String> {
            let items = &self.0.lock().unwrap().0;
            let path = |item: &Item| {
                let (mut path, mut parent) = (item.name.clone(), &item.parent);
                while let Some(above) = items.get(parent) {
                    path = format!("{}/{path}", above.name);
                    parent = &above.parent;
                }
                path
            };
            items
                .values()
                .filter(|item| !item.folder)
                .map(|item| {
                    (
                        path(item),
                        String::from_utf8_lossy(&item.bytes).into_owned(),
                    )
                })
                .collect()
        }

        fn calls(&self) -> usize {
            self.0.lock().unwrap().1
        }

        /// Все файлы, включая одинаковые пути в разных копиях.
        fn files(&self) -> usize {
            self.0
                .lock()
                .unwrap()
                .0
                .values()
                .filter(|item| !item.folder)
                .count()
        }
    }

    fn write(root: &Path, path: &str, text: &str) {
        std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        std::fs::write(root.join(path), text).unwrap();
    }

    fn tree(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
            .collect()
    }

    #[test]
    fn copy_follows_the_folder_and_never_loses_a_note() {
        let place = std::env::temp_dir().join(crate::app::id::unique_id("drive"));
        let (root, saved) = (place.join("Заметки"), place.join("state.json"));
        let fake = Fake::default();
        let run = |notes: &[(&str, &str)]| {
            let local = Local {
                root: root.clone(),
                notes: notes
                    .iter()
                    .map(|(id, path)| ((*id).to_owned(), (*path).to_owned()))
                    .collect(),
            };
            copy(&fake.disk(), &saved, "a@example.com", "К", &local).unwrap()
        };
        write(&root, "Сайт/Тексты/План.md", "один");
        write(&root, "Идея.md", "два");
        write(&root, "Вложения/фото.png", "картинка");
        let notes = [("n1", "Сайт/Тексты/План.md"), ("n2", "Идея.md")];
        let folder = run(&notes);
        let first = [
            ("К/Сайт/Тексты/План.md", "один"),
            ("К/Идея.md", "два"),
            ("К/Вложения/фото.png", "картинка"),
        ];
        assert_eq!(fake.tree(), tree(&first));
        let before = fake.calls();
        run(&notes);
        assert_eq!(
            fake.calls() - before,
            1,
            "без изменений проверяется только папка"
        );

        // Переименована и изменена; вторая удалена.
        write(&root, "Сайт/Итог.md", "один и ещё");
        let notes = [("n1", "Сайт/Итог.md")];
        assert_eq!(run(&notes), folder);
        let second = [
            ("К/Сайт/Итог.md", "один и ещё"),
            ("К/Удалённые/Идея.md", "два"),
            ("К/Вложения/фото.png", "картинка"),
        ];
        assert_eq!(fake.tree(), tree(&second));

        // Возврат на новом компьютере: удалённое остаётся на Диске.
        let back = place.join("back");
        let copies = fake.disk().copies().unwrap();
        assert_eq!(copies.len(), 1);
        fake.disk().fetch(&copies[0].id, &back).unwrap();
        assert_eq!(
            std::fs::read_to_string(back.join("Сайт/Итог.md")).unwrap(),
            "один и ещё"
        );
        assert!(back.join("Вложения/фото.png").exists() && !back.join(DELETED).exists());

        // Человек удалил на Диске вложенную папку, затем всю копию.
        fake.0
            .lock()
            .unwrap()
            .0
            .retain(|_, item| item.name != "Сайт" && item.name != "Итог.md");
        write(&root, "Сайт/Итог.md", "снова здесь");
        run(&notes);
        assert_eq!(
            fake.tree().get("К/Сайт/Итог.md").map(String::as_str),
            Some("снова здесь")
        );
        fake.0.lock().unwrap().0.get_mut(&folder).unwrap().trashed = true;
        assert_ne!(run(&notes), folder);
        assert_eq!(
            fake.files(),
            5,
            "прежняя копия остаётся в корзине Диска, новая полная"
        );

        // Пропавший с диска файл — не удалённая заметка.
        std::fs::remove_file(root.join("Сайт/Итог.md")).unwrap();
        run(&notes);
        assert_eq!(
            fake.tree()
                .keys()
                .filter(|path| path.contains(DELETED))
                .count(),
            1
        );
        std::fs::remove_dir_all(place).unwrap();
    }

    #[test]
    fn refusals_are_explained_in_plain_words() {
        assert_eq!(refusal(404, ""), Refusal::Missing);
        assert!(refusal(403, "storageQuotaExceeded")
            .text()
            .contains("закончилось место"));
        assert!(refusal(403, "userRateLimitExceeded")
            .text()
            .contains("подождать"));
        let away = Disk::with(|_| {
            Ok(Reply {
                location: Some("https://evil.example/".to_owned()),
                body: b"{\"id\":\"1\"}".to_vec(),
            })
        });
        assert!(
            away.upload(None, "a.md", "f", Vec::new()).is_err(),
            "файл не уходит на чужой адрес"
        );
    }
}

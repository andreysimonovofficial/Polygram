//! Доставка общей карты: главная копия на сервере, у каждого компьютера своя рабочая.
//!
//! Компьютер забирает изменённые разделы, объединяет их со своими правками и присылает результат.
//! Сервер принимает его, только если с тех пор ничего не изменилось. Объединяет `shared_map`.

use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::account::{background, ready};
use super::client::{Failure, Remote};
use super::secure::random_id;
use crate::app::backups::BackupKind;
use crate::app::shared_map::{self, difference, hash, manifest, merge, update, Doc, COMMANDS};
use crate::app::{persistence, voice::key_store, PolygramApp};

/// Меняется вместе с составом общей карты: разные версии Polygram её друг другу не портят.
const VERSION: u64 = 5;
const FILE: &str = "polygram.shared.json";
/// Сервер сам говорит об изменениях, редкая проверка нужна на случай потерянного сообщения.
const CHECK: Duration = Duration::from_secs(60);
/// Правки копятся столько перед отправкой: набор текста не должен слать карту по буквам.
const PAUSE: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(10);
/// Сервис аккаунта принимает до 1 МБ, шифрование увеличивает часть на треть.
pub(super) const PART: usize = 400 * 1024;
const MAX_MAP: usize = 256 * 1024 * 1024;

/// Последняя версия, одинаковая у этого компьютера и сервера.
#[derive(Clone, Default, Deserialize, Serialize)]
struct Common {
    /// Номер общей карты: у нового сервера он другой.
    map: String,
    doc: Doc,
}

struct Pulled {
    map: String,
    /// Разделы, изменённые на сервере с последней общей версии.
    changes: Doc,
}

enum Answer {
    Pulled(Result<Pulled, Failure>),
    /// `None` — карта сервера изменилась раньше, нужно объединить ещё раз.
    Sent(Doc, Result<Option<String>, Failure>),
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Saved {
    /// Номер общей карты, которую хранит этот сервер. Пусто — её ещё никто не прислал.
    hosted: String,
    common: Option<Common>,
    /// Отпечаток карты, которая уже есть в интернете.
    backup: String,
}

#[derive(Default)]
pub(super) struct SharedMap {
    saved: Saved,
    waiting: Option<Receiver<Answer>>,
    next: Option<Instant>,
    /// Номер сохранения, после которого карта уже сверена.
    seen: u64,
    pub(super) synced: bool,
    pub(super) notice: String,
    /// Сторона сервера: незаконченные передачи и последнее, о чём сообщили остальным.
    uploads: HashMap<String, Vec<u8>>,
    downloads: HashMap<String, Vec<u8>>,
    told: Option<BTreeMap<String, String>>,
    told_at: u64,
    /// Изменения ключей, о которых уже сообщили.
    told_keys: u64,
    checked: Option<Instant>,
}

impl SharedMap {
    pub(super) fn load(&mut self) {
        self.saved = std::fs::read(FILE)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
    }

    /// Пусто — общей карты с сервером ещё нет.
    pub(super) fn shared_id(&self) -> &str {
        self.saved.common.as_ref().map_or("", |common| &common.map)
    }

    pub(super) fn last_backup(&self) -> &str {
        &self.saved.backup
    }

    pub(super) fn remember_backup(&mut self, print: String) {
        self.saved.backup = print;
        self.save();
    }

    pub(super) fn wake(&mut self) {
        self.next = None;
    }

    fn save(&mut self) {
        if cfg!(test) {
            return;
        }
        let saved = serde_json::to_vec(&self.saved)
            .map_err(|error| error.to_string())
            .and_then(|data| {
                let temporary = format!("{FILE}.tmp");
                std::fs::write(&temporary, data)
                    .and_then(|()| std::fs::rename(&temporary, FILE))
                    .map_err(|error| error.to_string())
            });
        if let Err(error) = saved {
            self.notice = format!("Общая карта не сохранена: {error}");
        }
    }
}

/// Делит длинное содержание на части и собирает его обратно.
fn send_parts(remote: &Remote, data: &[u8]) -> Result<(), Failure> {
    for (index, part) in data.chunks(PART).enumerate() {
        remote.map(json!({ "op": "map_part", "first": index == 0, "data": encode(part) }))?;
    }
    Ok(())
}

pub(super) fn encode(data: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(data)
}

pub(super) fn decode(value: &Value) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(value.as_str()?)
        .ok()
}

fn unclear() -> Failure {
    Failure::Refused("Сервер прислал непонятную карту. Обновите на нём Polygram.".to_owned())
}

fn pull(remote: &Remote, common: &Common) -> Result<Pulled, Failure> {
    let state = remote.map(json!({ "op": "map" }))?;
    if state["version"] != VERSION {
        return Err(Failure::Refused(
            "на сервере другая версия Polygram, она скоро обновится сама.".to_owned(),
        ));
    }
    let map = state["map"].as_str().unwrap_or_default().to_owned();
    let theirs: BTreeMap<String, String> =
        serde_json::from_value(state["sections"].clone()).map_err(|_| unclear())?;
    let empty = Doc::new();
    // С другой общей картой сравнивать нечего: она забирается целиком.
    let known = if common.map == map {
        &common.doc
    } else {
        &empty
    };
    let mine = manifest(known);
    let changed: Vec<&String> = theirs
        .iter()
        .filter(|(name, hash)| mine.get(*name) != Some(hash))
        .map(|(name, _)| name)
        .collect();
    let mut changes: Doc = mine
        .keys()
        .filter(|name| !theirs.contains_key(*name))
        .map(|name| (name.clone(), Value::Null))
        .collect();
    if changed.is_empty() {
        return Ok(Pulled { map, changes });
    }
    // Журнал команд только растёт, поэтому забирается лишь его новая часть.
    let journal = known.get(COMMANDS).and_then(Value::as_array);
    let have =
        json!({ "count": journal.map_or(0, Vec::len), "hash": known.get(COMMANDS).map(hash) });
    let (mut data, mut part) = (Vec::new(), 0);
    loop {
        let answer = remote
            .map(json!({ "op": "map_get", "sections": changed, "journal": have, "part": part }))?;
        data.extend(decode(&answer["data"]).ok_or_else(unclear)?);
        if answer["last"] == true {
            break;
        }
        part += 1;
        if data.len() > MAX_MAP {
            return Err(unclear());
        }
    }
    let mut sections: Doc = serde_json::from_slice(&data).map_err(|_| unclear())?;
    if let Some(tail) = sections.remove(TAIL) {
        sections.insert(COMMANDS.to_owned(), joined(known.get(COMMANDS), &tail));
    }
    changes.extend(sections);
    Ok(Pulled { map, changes })
}

/// Вместо всего журнала команд передаётся только его новая часть.
const TAIL: &str = "commands+";

fn joined(start: Option<&Value>, tail: &Value) -> Value {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    Value::Array([start.map(list).unwrap_or_default(), list(tail)].concat())
}

fn send(remote: &Remote, common: &Common, changes: &Doc) -> Result<Option<String>, Failure> {
    let mut sections = changes.clone();
    if let (Some(Value::Array(old)), Some(Value::Array(new))) =
        (common.doc.get(COMMANDS), changes.get(COMMANDS))
    {
        if new.starts_with(old) {
            sections.insert(TAIL.to_owned(), json!(new[old.len()..]));
            sections.remove(COMMANDS);
        }
    }
    let expected: BTreeMap<&String, Option<String>> = changes
        .keys()
        .map(|name| (name, common.doc.get(name).map(hash)))
        .collect();
    let data =
        serde_json::to_vec(&sections).map_err(|error| Failure::Refused(error.to_string()))?;
    send_parts(remote, &data)?;
    let answer = remote.map(
        json!({ "op": "map_put", "version": VERSION, "map": common.map, "expected": expected }),
    )?;
    Ok(answer["map"].as_str().map(str::to_owned))
}

impl crate::app::claude::ClaudeState {
    /// Карта общая с другими компьютерами аккаунта.
    pub(crate) fn shares_map(&self) -> bool {
        !self.links.map.shared_id().is_empty() || !self.links.map.saved.hosted.is_empty()
    }
}

impl PolygramApp {
    /// Сверяет карту с сервером, когда что-то изменилось здесь или там.
    pub(crate) fn tick_shared_map(&mut self, ctx: &egui::Context) {
        self.tell_about_map();
        let links = &mut self.claude.links;
        if let Some(answer) = ready(ctx, &mut links.map.waiting) {
            self.accept_map(answer);
            return;
        }
        let links = &mut self.claude.links;
        if links.map.waiting.is_some() || !links.ready() || shared_map::busy(self) {
            return;
        }
        let saves = self.persistence.saves();
        let map = &mut self.claude.links.map;
        if saves != map.seen {
            map.seen = saves;
            let soon = Instant::now() + if cfg!(test) { Duration::ZERO } else { PAUSE };
            // Камера и окна тоже сохраняются, но общей карты не меняют.
            if self.map_differs() {
                let map = &mut self.claude.links.map;
                map.next = Some(map.next.map_or(soon, |next| next.min(soon)));
            }
        }
        let map = &mut self.claude.links.map;
        if let Some(wait) = map
            .next
            .and_then(|next| next.checked_duration_since(Instant::now()))
        {
            return ctx.request_repaint_after(wait);
        }
        map.next = Some(Instant::now() + CHECK);
        let common = map.saved.common.clone().unwrap_or_default();
        if let Some(remote) = self.claude.links.remote() {
            self.claude.links.map.waiting =
                Some(background(move || Answer::Pulled(pull(&remote, &common))));
        }
    }

    fn map_differs(&self) -> bool {
        let common = &self.claude.links.map.saved.common;
        common
            .as_ref()
            .is_none_or(|common| common.doc != shared_map::capture(self))
    }

    fn accept_map(&mut self, answer: Answer) {
        let result = match answer {
            Answer::Pulled(Ok(pulled)) => self.accept_pulled(pulled),
            Answer::Sent(changes, Ok(Some(id))) => {
                let map = &mut self.claude.links.map;
                let common = map.saved.common.get_or_insert_with(Common::default);
                common.map = id;
                update(&mut common.doc, changes);
                map.synced = true;
                map.save();
                Ok(())
            }
            Answer::Sent(_, Ok(None)) => {
                self.claude.links.map.next = None;
                Ok(())
            }
            Answer::Pulled(Err(error)) | Answer::Sent(_, Err(error)) => Err(error.text()),
        };
        let map = &mut self.claude.links.map;
        if let Err(error) = result {
            map.synced = false;
            map.notice = format!("Карта пока не сверена с сервером: {error}");
            map.next = Some(Instant::now() + RETRY);
        } else if map.notice.starts_with("Карта пока") {
            map.notice.clear();
        }
    }

    fn accept_pulled(&mut self, pulled: Pulled) -> Result<(), String> {
        if shared_map::busy(self) {
            self.claude.links.map.next = Some(Instant::now() + PAUSE);
            return Ok(());
        }
        let mine = shared_map::capture(self);
        let common = self
            .claude
            .links
            .map
            .saved
            .common
            .clone()
            .unwrap_or_default();
        let empty = |doc: &Doc| {
            doc.get(COMMANDS)
                .and_then(Value::as_array)
                .is_none_or(Vec::is_empty)
        };
        if pulled.map.is_empty() {
            // Общей карты ещё нет. За основу берётся карта этого компьютера, а если она пустая — карта сервера.
            if empty(&mine) && !empty(&pulled.changes) {
                shared_map::apply(self, difference(&mine, &pulled.changes))?;
            }
            let first = shared_map::capture(self);
            return self.send_map(Common::default(), first);
        }
        let known = common.map == pulled.map;
        let mut next = Common {
            map: pulled.map,
            doc: if known {
                common.doc.clone()
            } else {
                Doc::new()
            },
        };
        update(&mut next.doc, pulled.changes.clone());
        // Файл карты на этом компьютере пропал: пустая карта не должна стереть общую.
        let lost = known && empty(&mine) && !empty(&common.doc);
        if !known || lost {
            // Компьютер присоединяется к уже общей карте. Своя прежняя остаётся в резервной копии.
            if !empty(&mine) {
                persistence::backup_now(self, BackupKind::BeforeRestore)
                    .map_err(|error| format!("прежняя карта не сохранена копией: {error}"))?;
                self.claude.links.map.notice =
                    "Теперь здесь общая карта с сервера. Прежняя карта этого компьютера лежит в «Резервных копиях».".to_owned();
            }
            shared_map::apply(self, difference(&mine, &next.doc))?;
            return self.keep_common(next);
        }
        // А если пропала карта сервера, её возвращает этот компьютер.
        let server_lost = empty(&next.doc) && !empty(&common.doc);
        if !pulled.changes.is_empty() && !server_lost {
            let merged = merge(&common.doc, mine.clone(), &pulled.changes);
            if let Err(error) = shared_map::apply(self, difference(&mine, &merged)) {
                // Спорный раздел не собрался: остаётся версия сервера, своя — в резервной копии.
                eprintln!("Правки карты не объединены: {error}");
                persistence::backup_now(self, BackupKind::BeforeRestore)?;
                shared_map::apply(self, difference(&mine, &next.doc))?;
            }
            self.keep_common(next.clone())?;
        }
        let changes = difference(&next.doc, &shared_map::capture(self));
        if changes.is_empty() {
            self.claude.links.map.synced = true;
            return Ok(());
        }
        self.send_map(next, changes)
    }

    fn keep_common(&mut self, common: Common) -> Result<(), String> {
        let map = &mut self.claude.links.map;
        map.saved.common = Some(common);
        map.synced = true;
        map.save();
        Ok(())
    }

    fn send_map(&mut self, common: Common, changes: Doc) -> Result<(), String> {
        if let Some(remote) = self.claude.links.remote() {
            self.claude.links.map.waiting = Some(background(move || {
                let result = send(&remote, &common, &changes);
                Answer::Sent(changes, result)
            }));
        }
        Ok(())
    }

    /// Сторона сервера: команды другого компьютера о карте.
    pub(super) fn map_command(&mut self, device: &str, command: &Value) -> Result<Value, String> {
        match command["op"].as_str() {
            Some("map") => Ok(json!({
                "version": VERSION,
                "map": self.claude.links.map.saved.hosted,
                "sections": manifest(&shared_map::capture(self)),
            })),
            // Агент получает карту сервера, только если его узел есть на ней.
            Some("map_node") => {
                let hosted = &self.claude.links.map.saved.hosted;
                let known = !hosted.is_empty()
                    && command["map"] == hosted.as_str()
                    && self
                        .canvas
                        .objects
                        .iter()
                        .any(|object| command["node"] == object.id.as_str());
                known
                    .then(|| json!({}))
                    .ok_or_else(|| "Этого узла на карте сервера нет.".to_owned())
            }
            Some("map_get") => self.give_map(device, command),
            Some("map_part") => {
                let part = decode(&command["data"]).ok_or("Часть карты повреждена.")?;
                let upload = self
                    .claude
                    .links
                    .map
                    .uploads
                    .entry(device.to_owned())
                    .or_default();
                if command["first"] == true {
                    upload.clear();
                }
                if upload.len() + part.len() > MAX_MAP {
                    upload.clear();
                    return Err("Карта слишком большая.".to_owned());
                }
                upload.extend(part);
                Ok(json!({}))
            }
            Some("map_put") => self.take_map(device, command),
            Some("map_keys" | "map_keys_get" | "map_keys_put") => self.key_command(command),
            Some("map_files" | "map_file_put" | "map_file_get") => self.image_command(command),
            _ => Err("Сервер не знает эту команду. Обновите на нём Polygram.".to_owned()),
        }
    }

    fn give_map(&mut self, device: &str, command: &Value) -> Result<Value, String> {
        let part = command["part"].as_u64().unwrap_or_default() as usize;
        if part == 0 {
            let names: Vec<String> =
                serde_json::from_value(command["sections"].clone()).unwrap_or_default();
            let mut doc = shared_map::capture(self);
            doc.retain(|name, _| names.contains(name));
            let count = command["journal"]["count"].as_u64().unwrap_or_default() as usize;
            let start = doc
                .get(COMMANDS)
                .and_then(Value::as_array)
                .and_then(|all| all.get(..count))
                .map(|start| json!(start));
            if count > 0 && start.is_some_and(|start| command["journal"]["hash"] == hash(&start)) {
                if let Some(Value::Array(all)) = doc.remove(COMMANDS) {
                    doc.insert(TAIL.to_owned(), json!(all[count..]));
                }
            }
            let data = serde_json::to_vec(&doc).map_err(|error| error.to_string())?;
            self.claude
                .links
                .map
                .downloads
                .insert(device.to_owned(), data);
        }
        let downloads = &mut self.claude.links.map.downloads;
        let data = downloads.get(device).ok_or("Передача карты прервалась.")?;
        let start = (part * PART).min(data.len());
        let end = (start + PART).min(data.len());
        let (chunk, last) = (encode(&data[start..end]), end == data.len());
        if last {
            downloads.remove(device);
        }
        Ok(json!({ "data": chunk, "last": last }))
    }

    fn take_map(&mut self, device: &str, command: &Value) -> Result<Value, String> {
        let data = self
            .claude
            .links
            .map
            .uploads
            .remove(device)
            .ok_or("Передача карты прервалась.")?;
        if command["version"] != VERSION {
            return Err("на сервере другая версия Polygram, она скоро обновится сама.".to_owned());
        }
        if shared_map::busy(self) {
            return Err("На сервере сейчас меняют карту, отправка повторится.".to_owned());
        }
        let id = self.claude.links.map.saved.hosted.clone();
        if command["map"].as_str().unwrap_or_default() != id {
            return Ok(json!({ "stale": true }));
        }
        let mine = shared_map::capture(self);
        let mut changes: Doc =
            serde_json::from_slice(&data).map_err(|_| "Карта пришла повреждённой.".to_owned())?;
        if let Some(tail) = changes.remove(TAIL) {
            changes.insert(COMMANDS.to_owned(), joined(mine.get(COMMANDS), &tail));
        }
        if id.is_empty() {
            // Первая общая карта заменяет карту сервера целиком, прежняя остаётся в резервной копии.
            persistence::backup_now(self, BackupKind::BeforeRestore)?;
            shared_map::apply(self, difference(&mine, &changes))?;
            self.claude.links.map.saved.hosted = random_id()?;
            self.claude.links.map.save();
        } else {
            let expected: BTreeMap<String, Option<String>> =
                serde_json::from_value(command["expected"].clone())
                    .map_err(|_| "Неверная команда карты.".to_owned())?;
            let same = |name: &String| {
                expected
                    .get(name)
                    .is_some_and(|hash| *hash == mine.get(name).map(shared_map::hash))
            };
            if !changes.keys().all(same) {
                return Ok(json!({ "stale": true }));
            }
            shared_map::apply(self, changes)?;
        }
        Ok(json!({ "map": self.claude.links.map.saved.hosted }))
    }

    /// Сервер сообщает остальным, что карта изменилась. Самой карты в сообщении нет.
    fn tell_about_map(&mut self) {
        let links = &self.claude.links;
        let keys = key_store::changes();
        let same = self.persistence.saves() == links.map.told_at && keys == links.map.told_keys;
        if !links.host.settings.server || links.map.saved.hosted.is_empty() || same {
            return;
        }
        if links
            .map
            .checked
            .is_some_and(|checked| checked.elapsed() < PAUSE)
        {
            return;
        }
        let now = manifest(&shared_map::capture(self));
        let links = &mut self.claude.links;
        links.map.checked = Some(Instant::now());
        links.map.told_at = self.persistence.saves();
        let same_keys = std::mem::replace(&mut links.map.told_keys, keys) == keys;
        if same_keys && links.map.told.as_ref() == Some(&now) {
            return;
        }
        links.map.told = Some(now);
        let Some(api) = links.account.api() else {
            return;
        };
        let devices = links
            .account
            .listing
            .iter()
            .flat_map(|listing| &listing.devices);
        let online: Vec<String> = devices
            .filter(|device| device.online && links.host.settings.devices.contains(&device.id))
            .map(|device| device.id.clone())
            .collect();
        std::thread::spawn(move || {
            for device in online {
                let _ = api.send(&device, &json!({ "step": "changed" }));
            }
        });
    }
}

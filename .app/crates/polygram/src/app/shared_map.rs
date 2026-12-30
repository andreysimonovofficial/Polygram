//! Общая часть карты: её видят все компьютеры одного аккаунта.
//!
//! Карта делится на разделы: журнал команд, каждый чат, источник, список дел. По сети идут только
//! изменённые разделы, а правки двух компьютеров объединяются относительно последней общей версии.
//! Камера, окно, ключи, папки и выбор на экране остаются у каждого компьютера свои.
//! Решение описано в `docs/DECISIONS/ADR-016-one-map.md`.

use std::collections::{BTreeMap, BTreeSet};

use polygram_core::{id_allocator::allocate_id, Command, Engine, Scope};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::{persistence, sources::model::SourceConfig, PolygramApp};

/// Разделы карты. В списке изменений `Null` означает удалённый раздел.
pub(crate) type Doc = BTreeMap<String, Value>;

pub(crate) const COMMANDS: &str = "commands";
const PRODUCTION: &str = "production";
const PROFILE: &str = "profile";
const CHAT: &str = "chat/";
const SESSIONS: &str = "sessions/";
const NODE: &str = "node/";
const NOTE: &str = "note/";
/// Видимые номера показателей.
const METRIC_IDS: &str = "metric_ids";
const MEETING: &str = "meeting/";
const SOURCE: &str = "source/";
/// История одного дня одного компьютера: `history/2027-01-01/КОМПЬЮТЕР`.
const HISTORY: &str = "history/";
const ORIGINS: &str = "origins";
/// Разделы одного Отдела или Процесса: при смене его номера переезжают вместе с ним.
const OF_NODE: [&str; 3] = [CHAT, SESSIONS, NODE];

/// У каждого компьютера свои: какой Запрос он уже видел и время последнего запроса.
const OWN_PRODUCTION: [&str; 1] = ["seen"];
const OWN_SOURCE: [&str; 2] = ["last_attempt", "last_error"];

fn this_computer() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

pub(crate) fn hash(value: &Value) -> String {
    let text = value.to_string();
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Отпечатки разделов: по ним видно, что изменилось, без самих данных.
pub(crate) fn manifest(doc: &Doc) -> BTreeMap<String, String> {
    doc.iter()
        .map(|(name, value)| (name.clone(), hash(value)))
        .collect()
}

/// Что нужно изменить в `from`, чтобы получить `to`.
pub(crate) fn difference(from: &Doc, to: &Doc) -> Doc {
    let removed = from
        .keys()
        .filter(|name| !to.contains_key(*name))
        .map(|name| (name.clone(), Value::Null));
    let changed = to
        .iter()
        .filter(|(name, value)| from.get(*name) != Some(value));
    changed
        .map(|(name, value)| (name.clone(), value.clone()))
        .chain(removed)
        .collect()
}

pub(crate) fn update(doc: &mut Doc, changes: Doc) {
    for (name, value) in changes {
        if value.is_null() {
            doc.remove(&name);
        } else {
            doc.insert(name, value);
        }
    }
}

fn value(data: &impl Serialize) -> Value {
    serde_json::to_value(data).unwrap_or_default()
}

/// Шаг Claude Code живёт в папке одного компьютера, поэтому в общей карте у папки есть его имя.
fn rename_steps(value: &mut Value, rename: &impl Fn(&str) -> Option<String>) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| rename_steps(item, rename)),
        Value::Object(fields) => {
            if fields.contains_key("session") && fields.contains_key("message") {
                if let Some(name) = fields
                    .get("folder")
                    .and_then(Value::as_str)
                    .and_then(rename)
                {
                    fields.insert("folder".to_owned(), json!(name));
                }
            }
            fields
                .values_mut()
                .for_each(|item| rename_steps(item, rename));
        }
        _ => {}
    }
}

/// `C:\Папка` — местная, `сервер:C:\Папка` и `компьютер ИМЯ:C:\Папка` уже подписаны.
fn publish(value: &mut Value, computer: &str) {
    rename_steps(value, &|folder| {
        let signed = folder.starts_with("сервер:") || folder.starts_with("компьютер ");
        (!signed && !folder.is_empty()).then(|| format!("компьютер {computer}:{folder}"))
    });
}

fn unpublish(value: &mut Value, computer: &str) {
    let mine = format!("компьютер {computer}:");
    rename_steps(value, &|folder| {
        folder.strip_prefix(&mine).map(str::to_owned)
    });
}

/// Общая часть открытой карты.
pub(crate) fn capture(app: &PolygramApp) -> Doc {
    capture_on(app, &this_computer())
}

pub(super) fn capture_on(app: &PolygramApp, computer: &str) -> Doc {
    let sidebar = &app.sidebar;
    let mut doc = Doc::new();
    doc.insert(COMMANDS.to_owned(), value(&app.engine.command_journal()));
    doc.insert(
        PROFILE.to_owned(),
        json!({ "poly_description": sidebar.poly_description, "user_name": sidebar.user_name.trim(),
            "internet_backups": sidebar.internet_backups }),
    );
    let mut production = value(&app.runs.snapshot());
    if let Some(fields) = production.as_object_mut() {
        fields.retain(|name, _| !OWN_PRODUCTION.contains(&name.as_str()));
    }
    doc.insert(PRODUCTION.to_owned(), production);
    for (id, messages) in &sidebar.chats {
        let mut section = value(messages);
        publish(&mut section, computer);
        doc.insert(format!("{CHAT}{id}"), section);
    }
    for (id, sessions) in &sidebar.sessions {
        let mut section = value(sessions);
        publish(&mut section, computer);
        for session in section.as_array_mut().into_iter().flatten() {
            if session["device"].as_str().unwrap_or_default().is_empty() {
                session["device"] = json!(computer);
            }
        }
        doc.insert(format!("{SESSIONS}{id}"), section);
    }
    for (id, config) in &sidebar.node_configs {
        let mut section = value(config);
        publish(&mut section, computer);
        if let Some(claude) = section.get_mut("claude").and_then(Value::as_object_mut) {
            claude.remove("folder");
        }
        doc.insert(format!("{NODE}{id}"), section);
    }
    for (id, note) in sidebar.notes.items() {
        doc.insert(format!("{NOTE}{id}"), value(note));
    }
    if !sidebar.metric_ids.is_empty() {
        doc.insert(METRIC_IDS.to_owned(), value(&sidebar.metric_ids));
    }
    for (id, meeting) in &sidebar.meetings {
        let mut section = value(meeting);
        // Очередь слова ведёт один компьютер, остальные видят только его имя.
        let running = section
            .as_object_mut()
            .and_then(|fields| fields.remove("round"))
            .is_some();
        if running {
            section["device"] = json!(computer);
        }
        doc.insert(format!("{MEETING}{id}"), section);
    }
    doc.insert(ORIGINS.to_owned(), value(app.history.origins()));
    let mut days: BTreeMap<String, Vec<&super::history::Entry>> = BTreeMap::new();
    for entry in app.history.entries() {
        days.entry(format!("{HISTORY}{}/{}", entry.day(), entry.device))
            .or_default()
            .push(entry);
    }
    doc.extend(
        days.into_iter()
            .map(|(name, entries)| (name, value(&entries))),
    );
    for source in app.sources.registry().sources() {
        let mut section = value(source);
        if let Some(fields) = section.as_object_mut() {
            fields.retain(|name, _| !OWN_SOURCE.contains(&name.as_str()));
        }
        doc.insert(format!("{SOURCE}{}", source.id), section);
    }
    doc
}

/// Перерисовка карты во время перетаскивания сбила бы его.
pub(crate) fn busy(app: &PolygramApp) -> bool {
    persistence::is_frozen(app)
        || app.drag.start_screen.is_some()
        || app.drag.metric_start.is_some()
        || app.selection_box_start.is_some()
}

fn read<T: DeserializeOwned>(name: &str, value: Value) -> Result<T, String> {
    serde_json::from_value(value)
        .map_err(|error| format!("раздел карты «{name}» не читается: {error}"))
}

/// Все разделы, уже проверенные: карта меняется целиком или не меняется совсем.
type Change = Box<dyn FnOnce(&mut PolygramApp)>;

/// Вносит изменённые разделы в открытую карту и сохраняет её.
pub(crate) fn apply(app: &mut PolygramApp, changes: Doc) -> Result<(), String> {
    apply_on(app, changes, &this_computer())
}

fn apply_on(app: &mut PolygramApp, changes: Doc, computer: &str) -> Result<(), String> {
    let mut ready: Vec<Change> = Vec::new();
    for (name, section) in changes {
        ready.push(prepare(app, &name, section, computer)?);
    }
    for change in ready {
        change(app);
    }
    app.sidebar.catalog_stale = true;
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)
}

fn prepare(
    app: &PolygramApp,
    name: &str,
    mut section: Value,
    computer: &str,
) -> Result<Change, String> {
    let gone = section.is_null();
    unpublish(&mut section, computer);
    if name == COMMANDS {
        let commands: Vec<Command> = if gone {
            Vec::new()
        } else {
            read(name, section)?
        };
        let (engine, _) = Engine::from_command_journal_migrating(commands)
            .map_err(|(index, error)| format!("команда карты №{}: {error}", index + 1))?;
        return Ok(Box::new(move |app| {
            app.record_user();
            app.history.skip_to(engine.command_journal().len());
            app.engine = engine;
        }));
    }
    if name == ORIGINS {
        let origins = if gone {
            BTreeMap::new()
        } else {
            read(name, section)?
        };
        return Ok(Box::new(move |app| app.history.adopt_origins(origins)));
    }
    if name == METRIC_IDS {
        let ids = if gone {
            BTreeMap::new()
        } else {
            read(name, section)?
        };
        return Ok(Box::new(move |app| app.sidebar.metric_ids = ids));
    }
    if name == PROFILE {
        let text = |field: &str| section[field].as_str().unwrap_or_default().to_owned();
        let (description, user) = (text("poly_description"), text("user_name"));
        let backups = section["internet_backups"] == true;
        return Ok(Box::new(move |app| {
            app.sidebar.internet_backups = backups;
            app.sidebar.poly_description = description;
            app.sidebar.user_name = user;
        }));
    }
    if name == PRODUCTION {
        let mut own = value(&app.runs.snapshot());
        if let (Some(own), Some(fields)) = (own.as_object_mut(), section.as_object()) {
            own.retain(|name, _| OWN_PRODUCTION.contains(&name.as_str()));
            own.extend(
                fields
                    .iter()
                    .filter(|(name, _)| !OWN_PRODUCTION.contains(&name.as_str()))
                    .map(|(name, value)| (name.clone(), value.clone())),
            );
        }
        let snapshot = read(name, own)?;
        return Ok(Box::new(move |app| app.runs.adopt(snapshot)));
    }
    let of = |prefix: &str| name.strip_prefix(prefix).map(str::to_owned);
    if let Some(id) = of(CHAT) {
        let messages = if gone {
            None
        } else {
            Some(read(name, section)?)
        };
        return Ok(Box::new(move |app| {
            set(&mut app.sidebar.chats, id, messages)
        }));
    }
    if let Some(id) = of(SESSIONS) {
        for session in section.as_array_mut().into_iter().flatten() {
            if session["device"] == computer {
                session["device"] = json!("");
            }
        }
        let sessions = if gone {
            None
        } else {
            Some(read(name, section)?)
        };
        return Ok(Box::new(move |app| {
            set(&mut app.sidebar.sessions, id, sessions)
        }));
    }
    if let Some(id) = of(NODE) {
        let config = if gone {
            None
        } else {
            Some(read::<super::sidebar::state::NodeAgentConfig>(
                name, section,
            )?)
        };
        return Ok(Box::new(move |app| {
            let folder = app.sidebar.node_config(&id).claude.folder;
            let config = config.map(|mut config| {
                config.claude.folder = folder;
                config
            });
            set(&mut app.sidebar.node_configs, id, config);
        }));
    }
    if let Some((day, of_computer)) = of(HISTORY).as_deref().and_then(|name| name.split_once('/')) {
        let entries = if gone {
            Vec::new()
        } else {
            read(name, section)?
        };
        let (day, of_computer) = (day.to_owned(), of_computer.to_owned());
        return Ok(Box::new(move |app| {
            let file = app.history_file();
            app.history.adopt(&day, &of_computer, entries, &file);
        }));
    }
    if let Some(id) = of(NOTE) {
        let note = if gone {
            None
        } else {
            Some(read(name, section)?)
        };
        return Ok(Box::new(move |app| app.sidebar.notes.set(id, note)));
    }
    if let Some(id) = of(MEETING) {
        let mut meeting = if gone {
            None
        } else {
            Some(read::<super::meetings::Meeting>(name, section)?)
        };
        if let Some(meeting) = meeting
            .as_mut()
            .filter(|meeting| meeting.device == computer)
        {
            meeting.device.clear();
        }
        return Ok(Box::new(move |app| {
            // Обсуждение продолжили на другом компьютере: здесь оно останавливается.
            if meeting
                .as_ref()
                .is_none_or(|meeting| !meeting.device.is_empty())
            {
                app.stop_round(&id);
            }
            if let (Some(meeting), Some(own)) = (meeting.as_mut(), app.sidebar.meetings.get(&id)) {
                meeting.round.clone_from(&own.round);
            }
            set(&mut app.sidebar.meetings, id, meeting);
        }));
    }
    if let Some(id) = of(SOURCE) {
        if gone {
            return Ok(Box::new(move |app| {
                app.sources.registry_mut().remove_source(&id);
            }));
        }
        let mut source: SourceConfig = read(name, section)?;
        return Ok(Box::new(move |app| {
            let registry = app.sources.registry_mut();
            if let Some(own) = registry.get(&source.id) {
                source.last_attempt = own.last_attempt;
                source.last_error.clone_from(&own.last_error);
                registry.update_source(source);
            } else {
                registry.add_source(source);
            }
        }));
    }
    // Раздел новой версии Polygram: старая его пропускает.
    Ok(Box::new(|_| {}))
}

fn set<T>(map: &mut BTreeMap<String, T>, id: String, value: Option<T>) {
    match value {
        Some(value) => map.insert(id, value),
        None => map.remove(&id),
    };
}

/// Объединяет правки этого компьютера (`mine`) с правками другого (`theirs`), начатые от `base`.
/// В споре за одно и то же поле побеждает этот компьютер: он присылает правку последним.
/// `theirs` содержит только изменённые разделы. Возвращает полную общую карту.
pub(crate) fn merge(base: &Doc, mut mine: Doc, theirs: &Doc) -> Doc {
    let absent = Value::Null;
    if let Some(their_commands) = theirs.get(COMMANDS) {
        let base_commands = base.get(COMMANDS).unwrap_or(&absent);
        merge_commands(base_commands, &mut mine, their_commands, base);
    }
    for (name, their) in theirs.iter().filter(|(name, _)| *name != COMMANDS) {
        let base = base.get(name).unwrap_or(&absent);
        let merged = merge_value(base, mine.get(name).unwrap_or(&absent), their);
        if merged.is_null() {
            mine.remove(name);
        } else {
            mine.insert(name.clone(), merged);
        }
    }
    mine
}

fn merge_value(base: &Value, mine: &Value, theirs: &Value) -> Value {
    if mine == theirs || theirs == base {
        return mine.clone();
    }
    // Удалённое на одном компьютере, но изменённое на другом, остаётся.
    if mine == base || mine.is_null() {
        return theirs.clone();
    }
    match (mine, theirs) {
        // Значение показателя записано как `{вид: число}`: два вида сразу не бывают.
        (Value::Object(own), Value::Object(their))
            if own.len() == 1 && their.len() == 1 && own.keys().ne(their.keys()) =>
        {
            mine.clone()
        }
        (Value::Object(mine), Value::Object(theirs)) => {
            let empty = Map::new();
            let base = base.as_object().unwrap_or(&empty);
            let names: BTreeSet<&String> = mine.keys().chain(theirs.keys()).collect();
            let field = |fields: &Map<String, Value>, name: &str| {
                fields.get(name).cloned().unwrap_or_default()
            };
            let merged = names.into_iter().filter_map(|name| {
                // Поле со значением `null` и отсутствующее поле читаются одинаково.
                let value =
                    merge_value(&field(base, name), &field(mine, name), &field(theirs, name));
                let known = mine.contains_key(name) && theirs.contains_key(name);
                (known || !value.is_null()).then(|| (name.clone(), value))
            });
            Value::Object(merged.collect())
        }
        (Value::Array(mine), Value::Array(theirs)) => Value::Array(merge_list(
            base.as_array().map_or(&[][..], Vec::as_slice),
            mine,
            theirs,
        )),
        _ => mine.clone(),
    }
}

fn merge_list(base: &[Value], mine: &[Value], theirs: &[Value]) -> Vec<Value> {
    let id = |item: &Value| item["id"].as_str().map(str::to_owned);
    if base
        .iter()
        .chain(mine)
        .chain(theirs)
        .all(|item| id(item).is_some())
    {
        let find = |list: &[Value], key: &Option<String>| {
            list.iter()
                .find(|item| id(item) == *key)
                .cloned()
                .unwrap_or_default()
        };
        let known: BTreeSet<Option<String>> = theirs.iter().map(id).collect();
        let theirs = theirs
            .iter()
            .map(|item| merge_value(&find(base, &id(item)), &find(mine, &id(item)), item));
        let own = mine.iter().filter(|item| !known.contains(&id(item)));
        let own = own.map(|item| merge_value(&find(base, &id(item)), item, &Value::Null));
        return theirs.chain(own).filter(|item| !item.is_null()).collect();
    }
    if mine.len() < base.len() || theirs.len() < base.len() {
        return mine.to_vec();
    }
    // Переписка только дописывается: новые сообщения обоих компьютеров идут друг за другом.
    let common = base
        .iter()
        .zip(mine)
        .zip(theirs)
        .map(|((base, mine), theirs)| merge_value(base, mine, theirs));
    let new = &theirs[base.len()..];
    let own = mine[base.len()..].iter().filter(|item| !new.contains(item));
    common
        .chain(new.iter().cloned())
        .chain(own.cloned())
        .collect()
}

/// Журнал команд только растёт: к чужому журналу дописываются свои новые команды.
fn merge_commands(base: &Value, mine: &mut Doc, theirs: &Value, base_doc: &Doc) {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let (base, theirs) = (list(base), list(theirs));
    let own = mine.get(COMMANDS).map(list).unwrap_or_default();
    if own == theirs || theirs == base {
        return;
    }
    if own == base {
        mine.insert(COMMANDS.to_owned(), Value::Array(theirs));
        return;
    }
    // Одну из карт вернули из резервной копии: она и остаётся, новое с другой дописывается к ней.
    let (start, tail) = match (own.starts_with(&base), theirs.starts_with(&base)) {
        (true, _) => {
            let same = own
                .iter()
                .zip(&theirs)
                .take_while(|(own, their)| own == their)
                .count();
            (theirs, own[same.max(base.len())..].to_vec())
        }
        (false, true) => (own, theirs[base.len()..].to_vec()),
        (false, false) => return,
    };
    let Ok(commands) = serde_json::from_value::<Vec<Command>>(Value::Array(start)) else {
        return;
    };
    let Ok((mut engine, _)) = Engine::from_command_journal_migrating(commands) else {
        return;
    };
    let mut renamed: BTreeMap<String, String> = BTreeMap::new();
    for mut command in tail {
        rename_objects(&mut command, &renamed);
        if command["cmd"] == "add_object" {
            // Оба компьютера могли дать новому объекту один и тот же номер.
            if let Some(id) = command["id"]
                .as_str()
                .filter(|id| engine.find_object(id).is_ok())
                .map(str::to_owned)
            {
                let taken: Vec<String> = engine
                    .geometry()
                    .objects
                    .iter()
                    .map(|object| object.id.clone())
                    .collect();
                let new = allocate_id(&taken);
                command["id"] = json!(new);
                renamed.insert(id, new);
            }
        }
        // Команда к объекту, удалённому на другом компьютере, пропускается.
        if let Ok(command) = serde_json::from_value::<Command>(command) {
            let _ = engine.apply(Scope::Root, command);
        }
    }
    for (old, new) in &renamed {
        for prefix in OF_NODE {
            let name = format!("{prefix}{old}");
            if base_doc.contains_key(&name) {
                continue;
            }
            if let Some(section) = mine.remove(&name) {
                mine.insert(format!("{prefix}{new}"), section);
            }
        }
    }
    mine.insert(COMMANDS.to_owned(), value(&engine.command_journal()));
}

fn rename_objects(command: &mut Value, renamed: &BTreeMap<String, String>) {
    for field in ["object", "parent", "from_object", "to_object"] {
        if let Some(new) = command[field].as_str().and_then(|id| renamed.get(id)) {
            command[field] = json!(new);
        }
    }
}

#[cfg(test)]
#[path = "shared_map_tests.rs"]
mod tests;

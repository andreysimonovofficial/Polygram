//! Одни и те же ключи на всех подтверждённых компьютерах аккаунта.
//!
//! Ключи лежат в хранилище Windows каждого компьютера и ходят только внутри зашифрованных сообщений.
//! Решение описано в `docs/DECISIONS/ADR-033-shared-keys.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::account::{background, ready};
use super::client::{Failure, Remote};
use super::secure::random_id;
use crate::app::voice::key_store::{self, CLAUDE, GEMINI, LITELLM};
use crate::app::PolygramApp;

const FILE: &str = "polygram.keys.json";
/// Без этой записи прежние отпечатки ничего не значат: хранилище Windows новое, и пропажа ключей в нём — не удаление.
const SALT: &str = "SHARED_KEYS_SALT";
/// Номер хранилища сервера: по нему видно, что ключи пропали вместе с хранилищем.
const STORE: &str = "SHARED_KEYS_STORE";
const CHECK: Duration = Duration::from_secs(60);
/// У корпорации бывают тысячи ключей: перечитывать их каждую минуту незачем.
const RARE: Duration = Duration::from_secs(15 * 60);
const MANY: usize = 300;
/// Сообщение аккаунта не больше 1 МБ, ключ Windows не длиннее 2,5 КБ.
const NAMES: usize = 1_000;
const SECRETS: usize = 100;

/// Хранилище Windows. Тесты настоящих ключей не касаются.
#[derive(Clone, Default)]
pub(super) struct Vault {
    #[cfg(test)]
    memory: std::sync::Arc<std::sync::Mutex<BTreeMap<String, (String, u64)>>>,
}

#[cfg(not(test))]
impl Vault {
    fn read(&self, name: &str) -> Result<Option<String>, String> {
        key_store::read(name)
    }

    fn set(&self, name: &str, secret: Option<&str>) -> Result<(), String> {
        secret.map_or_else(
            || key_store::remove(name),
            |secret| key_store::write(name, secret),
        )
    }

    fn written(&self, name: &str) -> u64 {
        key_store::written(name)
    }
}

#[cfg(test)]
impl Vault {
    fn read(&self, name: &str) -> Result<Option<String>, String> {
        Ok(self
            .memory
            .lock()
            .unwrap()
            .get(name)
            .map(|(secret, _)| secret.clone()))
    }

    fn set(&self, name: &str, secret: Option<&str>) -> Result<(), String> {
        let mut memory = self.memory.lock().unwrap();
        let time = memory.values().map(|(_, time)| time + 1).max().unwrap_or(1);
        match secret {
            Some(secret) => memory.insert(name.to_owned(), (secret.to_owned(), time)),
            None => memory.remove(name),
        };
        Ok(())
    }

    fn written(&self, name: &str) -> u64 {
        self.memory
            .lock()
            .unwrap()
            .get(name)
            .map_or(0, |(_, time)| *time)
    }
}

impl Vault {
    /// Случайная запись, которая создаётся один раз.
    fn own(&self, name: &str) -> Result<String, String> {
        if let Some(known) = self.read(name)? {
            return Ok(known);
        }
        let new = random_id()?;
        self.set(name, Some(&new))?;
        Ok(new)
    }
}

/// Отпечатки ключей, одинаковых здесь и на сервере. Самих ключей в файле нет.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct Common {
    salt: String,
    store: String,
    prints: BTreeMap<String, String>,
}

struct Done {
    common: Common,
    /// Ключи, которые изменились на этом компьютере.
    arrived: BTreeMap<String, Option<String>>,
    failure: Option<Failure>,
}

#[derive(Default)]
pub(super) struct SharedKeys {
    pub(super) vault: Vault,
    common: Option<Common>,
    work: Option<Receiver<Done>>,
    next: Option<Instant>,
    /// Состояние ключей и подключений, которое уже сверено.
    seen: Option<(u64, u64)>,
}

impl SharedKeys {
    pub(super) fn wake(&mut self) {
        self.next = None;
    }
}

fn print(salt: &str, name: &str, secret: &str) -> String {
    Sha256::digest(format!("{salt}\n{name}\n{secret}").as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Debug, PartialEq)]
enum Step {
    Same,
    Take,
    Give,
}

/// Меняет ключ та сторона, где его поменяли. Поменяли на обеих — остаётся записанный позже.
fn step(
    mine: Option<&str>,
    theirs: Option<&str>,
    common: Option<&str>,
    mine_is_newer: bool,
) -> Step {
    if mine == theirs {
        return Step::Same;
    }
    match (mine != common, theirs != common) {
        (false, _) => Step::Take,
        (true, false) => Step::Give,
        // Удалённый на одной стороне и заменённый на другой ключ остаётся.
        _ if mine.is_none() => Step::Take,
        _ if theirs.is_none() || mine_is_newer => Step::Give,
        _ => Step::Take,
    }
}

fn unclear() -> Failure {
    Failure::Refused("Сервер прислал непонятные ключи. Обновите на нём Polygram.".to_owned())
}

/// Сверяет ключи с сервером. Сделанное до обрыва связи сохраняется.
fn exchange(remote: &Remote, vault: &Vault, names: &[String], common: Common) -> Done {
    let mut done = Done {
        common,
        arrived: BTreeMap::new(),
        failure: None,
    };
    done.failure = names
        .chunks(NAMES)
        .find_map(|names| exchange_part(remote, vault, names, &mut done).err());
    done
}

fn exchange_part(
    remote: &Remote,
    vault: &Vault,
    names: &[String],
    done: &mut Done,
) -> Result<(), Failure> {
    let salt = vault.own(SALT).map_err(Failure::Refused)?;
    let answer = remote.map(json!({ "op": "map_keys", "salt": salt, "names": names }))?;
    let store = answer["store"].as_str().ok_or_else(unclear)?;
    if done.common.salt != salt || done.common.store != store {
        done.common = Common {
            salt: salt.clone(),
            store: store.to_owned(),
            prints: BTreeMap::new(),
        };
    }
    let own = |name: &str| {
        vault
            .read(name)
            .map(|secret| secret.map(|secret| print(&salt, name, &secret)))
            .map_err(Failure::Refused)
    };
    let mut wanted: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    for name in names {
        // О незнакомом ему ключе сервер молчит: это не значит, что ключ удалён.
        let Some(known) = answer["keys"].get(name) else {
            continue;
        };
        let (mine, theirs) = (own(name)?, known["print"].as_str().map(str::to_owned));
        let newer = vault.written(name) > known["written"].as_u64().unwrap_or_default();
        match step(
            mine.as_deref(),
            theirs.as_deref(),
            done.common.prints.get(name).map(String::as_str),
            newer,
        ) {
            Step::Same => remember(&mut done.common, name, mine),
            Step::Take => wanted.push((name.clone(), mine, theirs)),
            Step::Give => {
                let secret = vault.read(name).map_err(Failure::Refused)?;
                let given = secret.as_ref().map(|secret| print(&salt, name, secret));
                let answer = remote.map(json!({ "op": "map_keys_put", "salt": salt, "name": name, "expected": theirs, "secret": secret }))?;
                if answer["stale"] != true {
                    remember(&mut done.common, name, given);
                }
            }
        }
    }
    for part in wanted.chunks(SECRETS) {
        let asked: Vec<&String> = part
            .iter()
            .filter(|(_, _, theirs)| theirs.is_some())
            .map(|(name, ..)| name)
            .collect();
        let secrets = if asked.is_empty() {
            Value::Null
        } else {
            remote.map(json!({ "op": "map_keys_get", "names": asked }))?["secrets"].clone()
        };
        for (name, mine, theirs) in part {
            let secret = secrets.get(name).and_then(Value::as_str);
            let came = secret.map(|secret| print(&salt, name, secret));
            // Пока шёл ответ, ключ могли поменять здесь или там: тогда он ждёт следующей сверки.
            if came != *theirs || own(name)? != *mine {
                continue;
            }
            vault.set(name, secret).map_err(Failure::Refused)?;
            remember(&mut done.common, name, came);
            done.arrived.insert(name.clone(), secret.map(str::to_owned));
        }
    }
    Ok(())
}

fn remember(common: &mut Common, name: &str, print: Option<String>) {
    match print {
        Some(print) => common.prints.insert(name.to_owned(), print),
        None => common.prints.remove(name),
    };
}

impl PolygramApp {
    /// Ключи, которыми обмениваются компьютеры. Ключи самой связи и доступ агентов у каждого свои.
    fn shared_key_names(&self) -> BTreeSet<String> {
        let registry = self.sources.registry();
        let used = registry
            .sources()
            .iter()
            .map(|source| &source.auth_secret_ref);
        let references = registry
            .keys()
            .iter()
            .map(|key| &key.id)
            .chain(used)
            .filter(|reference| !reference.is_empty());
        references
            .map(|reference| key_store::source_name(reference))
            .chain([GEMINI, LITELLM, CLAUDE].map(str::to_owned))
            .collect()
    }

    pub(crate) fn tick_shared_keys(&mut self, ctx: &egui::Context) {
        if let Some(done) = ready(ctx, &mut self.claude.links.keys.work) {
            self.accept_keys(done);
            return;
        }
        let state = (key_store::changes(), self.sources.registry().revision());
        let links = &mut self.claude.links;
        // Сначала приходит карта: из неё известно, какие ключи нужны.
        if links.keys.work.is_some() || !links.map.synced || !links.ready() {
            return;
        }
        if links.keys.seen != Some(state) {
            links.keys.seen = Some(state);
            links.keys.next = None;
        }
        if links.keys.next.is_some_and(|next| next > Instant::now()) {
            return;
        }
        let Some(remote) = links.remote() else { return };
        let common = links.keys.common.get_or_insert_with(load).clone();
        let vault = links.keys.vault.clone();
        // Удалённый вместе с подключением ключ в карте уже не назван.
        let mut names = self.shared_key_names();
        names.extend(common.prints.keys().cloned());
        let names: Vec<String> = names.into_iter().collect();
        let keys = &mut self.claude.links.keys;
        keys.next = Some(Instant::now() + if names.len() > MANY { RARE } else { CHECK });
        keys.work = Some(background(move || {
            exchange(&remote, &vault, &names, common)
        }));
    }

    fn accept_keys(&mut self, done: Done) {
        if let Some(failure) = done.failure {
            // Сервер прежней версии ключей не передаёт. Повтор идёт в обычный срок.
            eprintln!("Ключи пока не сверены с сервером: {}", failure.text());
        }
        let keys = &mut self.claude.links.keys;
        if keys.common.as_ref() != Some(&done.common) {
            save(&done.common);
            keys.common = Some(done.common);
        }
        for (name, secret) in done.arrived {
            self.key_arrived(&name, secret);
        }
    }

    /// Ключом сразу начинают пользоваться: перезапуск и повторный ввод не нужны.
    fn key_arrived(&mut self, name: &str, secret: Option<String>) {
        if let Some(reference) = name.strip_prefix(&key_store::source_name("")) {
            self.sources.key_replaced(reference);
        } else if name == CLAUDE {
            self.claude.connect.has_key = secret.is_some();
        } else {
            self.voice.key_arrived(name, secret);
        }
        self.keys.read_again();
    }

    /// Сторона сервера: команды подтверждённого компьютера о ключах.
    pub(super) fn key_command(&mut self, command: &Value) -> Result<Value, String> {
        let vault = self.claude.links.keys.vault.clone();
        let shared = self.shared_key_names();
        let salt = command["salt"].as_str().unwrap_or_default();
        let names = || -> Result<Vec<String>, String> {
            serde_json::from_value(command["names"].clone())
                .map_err(|_| "Неверный список ключей.".to_owned())
        };
        match command["op"].as_str() {
            Some("map_keys") => {
                let mut keys = serde_json::Map::new();
                for name in names()? {
                    // Удалённое подключение сервер уже не называет, но ключ ещё может лежать у него.
                    let secret = if allowed(&name) {
                        vault.read(&name)?
                    } else {
                        None
                    };
                    if secret.is_none() && !shared.contains(&name) {
                        continue;
                    }
                    let print = secret.map(|secret| print(salt, &name, &secret));
                    let written = vault.written(&name);
                    keys.insert(name, json!({ "print": print, "written": written }));
                }
                Ok(json!({ "store": vault.own(STORE)?, "keys": keys }))
            }
            Some("map_keys_get") => {
                let mut secrets = serde_json::Map::new();
                for name in names()?
                    .into_iter()
                    .take(SECRETS)
                    .filter(|name| allowed(name))
                {
                    if let Some(secret) = vault.read(&name)? {
                        secrets.insert(name, json!(secret));
                    }
                }
                Ok(json!({ "secrets": secrets }))
            }
            _ => {
                let name = command["name"]
                    .as_str()
                    .filter(|name| allowed(name))
                    .ok_or("Такие ключи между компьютерами не передаются.")?;
                let now = vault.read(name)?.map(|secret| print(salt, name, &secret));
                if now.as_deref() != command["expected"].as_str() {
                    return Ok(json!({ "stale": true }));
                }
                let secret = command["secret"].as_str();
                vault.set(name, secret)?;
                self.key_arrived(name, secret.map(str::to_owned));
                Ok(json!({}))
            }
        }
    }
}

/// Ключи связи устройств и доступ агентов к карте никогда не покидают компьютер.
fn allowed(name: &str) -> bool {
    [GEMINI, LITELLM, CLAUDE].contains(&name)
        || name
            .strip_prefix(&key_store::source_name(""))
            .is_some_and(|reference| !reference.is_empty())
}

fn load() -> Common {
    if cfg!(test) {
        return Common::default();
    }
    std::fs::read(FILE)
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}

/// Потерянный файл не страшен: одинаковые ключи снова совпадут, из разных останется записанный позже.
fn save(common: &Common) {
    if cfg!(test) {
        return;
    }
    let temporary = format!("{FILE}.tmp");
    let saved = serde_json::to_vec(common).map_err(std::io::Error::other);
    if let Err(error) = saved
        .and_then(|data| std::fs::write(&temporary, data))
        .and_then(|()| std::fs::rename(&temporary, FILE))
    {
        eprintln!("Отметка о ключах не сохранена: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_changed_side_wins_and_a_lost_key_is_not_a_deleted_one() {
        let step = |mine, theirs, common, newer| super::step(mine, theirs, common, newer);
        assert_eq!(step(Some("a"), Some("a"), None, false), Step::Same);
        assert_eq!(
            step(None, Some("a"), None, true),
            Step::Take,
            "новый компьютер"
        );
        assert_eq!(step(Some("a"), None, None, false), Step::Give);
        assert_eq!(
            step(Some("b"), Some("a"), Some("a"), false),
            Step::Give,
            "заменили здесь"
        );
        assert_eq!(
            step(Some("a"), Some("b"), Some("a"), true),
            Step::Take,
            "заменили там"
        );
        assert_eq!(
            step(None, Some("a"), Some("a"), false),
            Step::Give,
            "удалили здесь"
        );
        assert_eq!(
            step(Some("a"), None, Some("a"), true),
            Step::Take,
            "удалили там"
        );
        assert_eq!(
            step(None, Some("b"), Some("a"), true),
            Step::Take,
            "замена важнее удаления"
        );
        assert_eq!(step(Some("b"), None, Some("a"), false), Step::Give);
        assert_eq!(step(Some("b"), Some("c"), Some("a"), true), Step::Give);
        assert_eq!(step(Some("b"), Some("c"), None, false), Step::Take);
    }

    #[test]
    fn only_keys_of_models_and_services_leave_the_computer() {
        assert!(allowed(GEMINI) && allowed("SOURCE_SECRET:youtube"));
        for own in [
            "DEVICE_TO_s",
            "DEVICE_FROM_a",
            "AGENT_ACCESS_KEY",
            "SOURCE_SECRET:",
            SALT,
            STORE,
            "",
        ] {
            assert!(!allowed(own), "{own}");
        }
    }
}

#[cfg(test)]
impl PolygramApp {
    pub(super) fn set_key_for_tests(&mut self, name: &str, secret: Option<&str>) {
        self.claude.links.keys.vault.set(name, secret).unwrap();
        self.claude.links.keys.wake();
    }

    pub(super) fn key_for_tests(&self, name: &str) -> Option<String> {
        self.claude.links.keys.vault.read(name).unwrap()
    }
}

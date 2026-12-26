//! Сторона сервера: запускает свой Claude Code по просьбе закреплённого ноутбука.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use super::handshake::{confirmed, Waiting};
use super::secure::{hex, random, unhex, Envelope, Kind, Secret, Side};
use super::store;
use crate::app::claude::run::{Event, Run};
use crate::app::claude::{ClaudeAccess, ClaudeStep, Request, Start, MAX_RUNS};
use crate::app::mcp::relay_bridge::{Link, Purpose, RelayBridge};

/// Есть файл — подключение разрешено. Секрет лежит отдельно, в хранилище Windows.
const SETTINGS: &str = "claude-server.json";
const PAIRING: Duration = Duration::from_secs(15 * 60);
/// Ноутбук молчит дольше — его работа останавливается: ответ некому получить.
const LEASE: Duration = Duration::from_secs(10 * 60);
const MAX_KEPT: usize = 30;

/// Что ноутбуку разрешено на этом компьютере.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Settings {
    pub(super) folders: Vec<String>,
    pub(super) access: ClaudeAccess,
    /// Устройство аккаунта, с которым создана связь; пусто — связь по коду.
    pub(super) linked_device: String,
}

/// Начатая связь: до согласия человека доступа нет.
enum Linking {
    Started(Waiting),
    Ready(String, Secret),
    /// Человек на ноутбуке согласился, ждём человека здесь.
    Asking(Asking),
}

/// Просьба, на которую отвечают на самом сервере. Пока она открыта, заменить её нельзя.
pub(super) struct Asking {
    device: String,
    secret: Secret,
    pub(super) name: String,
    pub(super) number: String,
    pub(super) folder: String,
    pub(super) access: ClaudeAccess,
}

struct Job {
    id: String,
    run: Option<Run>,
    finished: Option<JsonValue>,
    heard: Instant,
}

#[derive(Default)]
pub(super) struct Host {
    pub(super) enabled: bool,
    pub(super) settings: Settings,
    pub(super) secret: Option<Secret>,
    pairing_until: Option<Instant>,
    first_link_until: Option<Instant>,
    linking: Option<Linking>,
    /// Устройство, которому здесь отказали.
    refused: Option<String>,
    /// Связь только что создана: отметить сервер в аккаунте.
    pub(super) newly_linked: bool,
    reconnect: bool,
    /// Имя другого устройства и число сверки.
    pub(super) linked: Option<(String, String)>,
    /// Меняется при каждом запуске Polygram: старую команду нельзя прислать повторно.
    boot: String,
    jobs: Vec<Job>,
    /// Уже начатые работы: перехваченную команду нельзя выполнить ещё раз.
    started: HashSet<String>,
    bridge: RelayBridge,
    pub(super) notice: String,
}

fn read_allowed(allowed: &JsonValue) -> Result<(String, ClaudeAccess), String> {
    let folder = allowed["folder"].as_str().unwrap_or_default();
    if !Path::new(folder).is_absolute() || !Path::new(folder).is_dir() {
        return Err("Такой папки на сервере нет. Создайте её на нём или укажите другую.".to_owned());
    }
    let access = serde_json::from_value(allowed["access"].clone()).map_err(|_| "Неизвестный доступ.".to_owned())?;
    Ok((folder.to_owned(), access))
}

impl Host {
    pub(super) fn load(&mut self, ctx: &egui::Context) {
        let Ok(text) = std::fs::read_to_string(SETTINGS) else { return };
        match serde_json::from_str(&text) {
            Ok(settings) => self.settings = settings,
            Err(_) => return self.notice = "Настройки сервера повреждены, подключение выключено.".to_owned(),
        }
        self.secret = store::load(store::HOST).as_deref().and_then(Secret::from_stored);
        if self.secret.is_some() {
            self.enabled = true;
            self.connect(ctx);
        }
    }

    pub(super) fn turn_on(&mut self, ctx: &egui::Context) {
        self.enabled = true;
        self.save_settings();
        self.new_code(ctx);
    }

    /// Прежний код и закреплённый ноутбук перестают работать сразу.
    pub(super) fn turn_off(&mut self) {
        self.bridge.stop();
        self.jobs.clear();
        self.enabled = false;
        self.secret = None;
        self.pairing_until = None;
        self.settings.linked_device.clear();
        self.stop_waiting();
        let removed = match std::fs::remove_file(SETTINGS) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        };
        self.notice = removed.and(store::delete(store::HOST)).err().unwrap_or_default();
    }

    pub(super) fn new_code(&mut self, ctx: &egui::Context) {
        self.settings.linked_device.clear();
        self.stop_waiting();
        self.jobs.clear();
        self.notice.clear();
        let created = Secret::new().and_then(|secret| {
            store::save(store::HOST, &secret.stored())?;
            Ok(secret)
        });
        match created {
            Ok(secret) => {
                self.secret = Some(secret);
                self.pairing_until = Some(Instant::now() + PAIRING);
                self.wait_for_first_link();
                self.connect(ctx);
            }
            Err(error) => self.notice = error,
        }
    }

    /// Ноутбук уже закреплён. Код, которым никто не воспользовался, места не занимает.
    pub(super) fn taken(&self) -> bool {
        self.secret.as_ref().is_some_and(|secret| secret.device.is_some())
    }

    /// 15 минут после входа или разрешения подключаться принимает первую связь от устройства того же аккаунта.
    pub(super) fn wait_for_first_link(&mut self) {
        if !self.taken() {
            self.first_link_until = Some(Instant::now() + PAIRING);
        }
    }

    pub(super) fn stop_waiting(&mut self) {
        self.first_link_until = None;
        self.linking = None;
        self.linked = None;
    }

    pub(super) fn first_link_left(&self) -> Option<Duration> {
        self.first_link_until.filter(|_| !self.taken())?.checked_duration_since(Instant::now()).filter(|left| !left.is_zero())
    }

    /// Сообщение другого устройства того же аккаунта. Отправителя называет сервис аккаунта.
    pub(super) fn link_request(&mut self, device: &str, name: &str, message: &JsonValue) -> Result<JsonValue, String> {
        let step = message["step"].as_str().unwrap_or_default();
        if let Some(secret) = self.secret.as_ref().filter(|_| self.taken()) {
            // Ответ на согласие мог потеряться: то же устройство присылает его ещё раз.
            let repeated = step == "confirm" && self.settings.linked_device == device;
            return match repeated.then(|| confirmed(secret, message)).flatten() {
                Some(_) => Ok(json!({})),
                None => Err("Этот сервер уже связан. Сначала отключите на нём прежний ноутбук.".to_owned()),
            };
        }
        if self.first_link_left().is_none() {
            self.stop_waiting();
            return Err("Время первой связи вышло. Разрешите её на том устройстве ещё раз.".to_owned());
        }
        match step {
            "hello" if self.asking().is_some() => {
                Err("На сервере уже открыта просьба о связи. Сначала ответьте на неё.".to_owned())
            }
            "hello" => {
                self.refused = None;
                let (waiting, reply) = Waiting::start(device, message)?;
                self.linking = Some(Linking::Started(waiting));
                self.linked = None;
                Ok(reply)
            }
            "key" => {
                let Some(Linking::Started(waiting)) = self.linking.take() else {
                    return Err("Связь не начата. Повторите.".to_owned());
                };
                let ready = waiting.finish(device, message)?;
                self.linked = Some((name.to_owned(), ready.number));
                self.linking = Some(Linking::Ready(device.to_owned(), ready.secret));
                Ok(json!({}))
            }
            "confirm" => {
                if self.refused.as_deref() == Some(device) {
                    return Err("На сервере нажали «Отказать». Связь не создана.".to_owned());
                }
                let secret = match &self.linking {
                    Some(Linking::Ready(known, secret)) if known == device => secret.clone(),
                    Some(Linking::Asking(asking)) if asking.device == device => asking.secret.clone(),
                    _ => return Err("Связь не начата. Повторите.".to_owned()),
                };
                let allowed = confirmed(&secret, message).ok_or("Согласие не прошло проверку. Связь не создана.")?;
                let (folder, access) = read_allowed(&allowed)?;
                if self.asking().is_none() {
                    let number = self.linked.as_ref().map(|(_, number)| number.clone()).unwrap_or_default();
                    let (device, name) = (device.to_owned(), name.to_owned());
                    self.linking = Some(Linking::Asking(Asking { device, secret, name, number, folder, access }));
                }
                Ok(json!({ "waiting": true }))
            }
            "cancel" => {
                if self.asking().is_some_and(|asking| asking.device == device) {
                    self.linking = None;
                    self.linked = None;
                }
                Ok(json!({}))
            }
            _ => Err("Сервер не знает эту команду. Обновите на нём Polygram.".to_owned()),
        }
    }

    /// Просьба, на которую ещё можно ответить.
    pub(super) fn asking(&self) -> Option<&Asking> {
        self.first_link_left()?;
        match &self.linking {
            Some(Linking::Asking(asking)) => Some(asking),
            _ => None,
        }
    }

    /// Ответ человека на самом сервере: только здесь ноутбук получает доступ.
    pub(super) fn decide(&mut self, agreed: bool) {
        if self.asking().is_none() {
            return self.stop_waiting();
        }
        let Some(Linking::Asking(asking)) = self.linking.take() else { return };
        self.linked = None;
        if !agreed {
            self.refused = Some(asking.device);
            return;
        }
        if let Err(error) = store::save(store::HOST, &asking.secret.stored()) {
            self.notice = error;
            return;
        }
        self.grant(asking.folder, asking.access);
        self.settings.linked_device = asking.device;
        self.save_settings();
        self.secret = Some(asking.secret);
        self.enabled = true;
        self.first_link_until = None;
        self.newly_linked = true;
        self.reconnect = true;
    }

    /// Папка и доступ, которые человек подтвердил на связанном ноутбуке.
    fn allow(&mut self, allowed: &JsonValue) -> Result<(), String> {
        let (folder, access) = read_allowed(allowed)?;
        self.grant(folder, access);
        Ok(())
    }

    fn grant(&mut self, folder: String, access: ClaudeAccess) {
        self.settings.access = access;
        if !self.settings.folders.contains(&folder) {
            self.settings.folders.push(folder);
        }
    }

    fn connect(&mut self, ctx: &egui::Context) {
        self.boot = random::<16>().map(|bytes| hex(&bytes)).unwrap_or_default();
        self.started.clear();
        if self.boot.is_empty() {
            return;
        }
        if let Some(secret) = &self.secret {
            if let Err(error) = self.bridge.start(ctx, Purpose::ClaudeCode, &secret.route()) {
                self.notice = error;
            }
        }
    }

    pub(super) fn save_settings(&mut self) {
        // Тесты не создают файл в папке проекта.
        if cfg!(test) {
            return;
        }
        let saved = serde_json::to_vec_pretty(&self.settings)
            .map_err(|error| error.to_string())
            .and_then(|data| std::fs::write(SETTINGS, data).map_err(|error| error.to_string()));
        if let Err(error) = saved {
            self.notice = format!("Настройки сервера не сохранены: {error}");
        }
    }

    pub(super) fn link(&self) -> Link {
        self.bridge.link()
    }

    /// Сколько ещё действует код, если ноутбук не закреплён.
    pub(super) fn pairing_left(&self) -> Option<Duration> {
        self.secret.as_ref().filter(|secret| secret.device.is_none())?;
        self.pairing_until?.checked_duration_since(Instant::now())
    }

    pub(super) fn running(&self) -> usize {
        self.jobs.iter().filter(|job| job.finished.is_none()).count()
    }

    pub(super) fn tick(&mut self, ctx: &egui::Context) {
        if !self.enabled {
            return;
        }
        if std::mem::take(&mut self.reconnect) {
            self.connect(ctx);
        }
        if let Some(secret) = &self.secret {
            if let Err(error) = self.bridge.tick(ctx, Purpose::ClaudeCode, &secret.route()) {
                self.notice = error;
            }
        }
        self.advance();
    }

    fn advance(&mut self) {
        for job in &mut self.jobs {
            let Some(run) = &mut job.run else { continue };
            while let Some(event) = run.poll() {
                if let Event::Finished { result, session } = event {
                    let (text, failed) = match result {
                        Ok(text) => (text, false),
                        Err(text) => (text, true),
                    };
                    job.finished = Some(json!({
                        "text": text, "failed": failed, "session": session, "message": run.last_message,
                    }));
                    break;
                }
            }
            if job.finished.is_some() {
                job.run = None;
            }
        }
        self.jobs.retain(|job| job.heard.elapsed() < LEASE);
    }

    /// Отвечает на сообщение из интернета. Непонятное получает один и тот же отказ.
    pub(super) fn answer(&mut self, body: &str, key: Result<Option<String>, String>) -> String {
        let denied = r#"{"denied":true}"#.to_owned();
        let Ok(envelope) = serde_json::from_str::<Envelope>(body) else { return denied };
        let Some(secret) = self.secret.clone().filter(|_| self.enabled) else { return denied };
        let Some(command) = secret.open(Side::Laptop, &envelope) else { return denied };
        let result = match envelope.kind {
            Kind::Pair => match self.pair(&command) {
                Ok(()) => Ok(json!({})),
                Err(Some(error)) => Err(error),
                Err(None) => return denied,
            },
            Kind::Work => self.work(&command, key),
        };
        let reply = result.unwrap_or_else(|error| json!({ "error": error }));
        secret
            .seal(envelope.kind, Side::Server, &envelope.id, &reply)
            .and_then(|sealed| serde_json::to_string(&sealed).map_err(|error| error.to_string()))
            .unwrap_or(denied)
    }

    /// Закрепляет первый ноутбук. Повтор того же ноутбука безопасен: ответ мог потеряться.
    fn pair(&mut self, command: &JsonValue) -> Result<(), Option<String>> {
        let device = command["device"].as_str().and_then(unhex).ok_or(None)?;
        let open = self.pairing_left().is_some();
        let secret = self.secret.as_mut().ok_or(None)?;
        match secret.device {
            Some(known) if known == device => return Ok(()),
            Some(_) => return Err(None),
            None if !open => return Err(Some("Код устарел. Создайте на сервере новый.".to_owned())),
            None => {}
        }
        let paired = secret.with_device(device);
        store::save(store::HOST, &paired.stored()).map_err(Some)?;
        *secret = paired;
        self.pairing_until = None;
        Ok(())
    }

    fn work(&mut self, command: &JsonValue, key: Result<Option<String>, String>) -> Result<JsonValue, String> {
        let text = |name: &str| command[name].as_str().unwrap_or_default().to_owned();
        if text("op") == "info" {
            return Ok(json!({
                "boot": self.boot, "folders": self.settings.folders, "access": self.settings.access,
            }));
        }
        if text("boot") != self.boot {
            return Err("Polygram на сервере перезапустился, работа прервана. Отправьте сообщение ещё раз.".to_owned());
        }
        let id = text("run");
        match text("op").as_str() {
            "start" => self.start(id, command, key),
            "poll" => {
                self.advance();
                let job = self
                    .jobs
                    .iter_mut()
                    .find(|job| job.id == id)
                    .ok_or("Сервер остановил эту работу.")?;
                job.heard = Instant::now();
                Ok(json!({
                    "activity": job.run.as_ref().map(|run| run.activity.clone()),
                    "finished": job.finished,
                }))
            }
            // Человек подтвердил на ноутбуке другую папку или доступ.
            "allow" => {
                self.allow(command)?;
                self.save_settings();
                Ok(json!({}))
            }
            "stop" => {
                self.jobs.retain(|job| job.id != id);
                Ok(json!({}))
            }
            _ => Err("Сервер не знает эту команду. Обновите на нём Polygram.".to_owned()),
        }
    }

    fn start(&mut self, id: String, command: &JsonValue, key: Result<Option<String>, String>) -> Result<JsonValue, String> {
        // Повтор после обрыва связи не запускает работу второй раз.
        if self.jobs.iter().any(|job| job.id == id) {
            return Ok(json!({}));
        }
        if self.started.contains(&id) {
            return Err("Эта работа уже закончена.".to_owned());
        }
        if self.running() >= MAX_RUNS {
            return Ok(json!({ "busy": true }));
        }
        let request = self.checked(&id, command)?;
        let start = checked_start(&command["start"], &request)?;
        let run = Run::start(request, &start, key?.as_deref())?;
        if self.jobs.len() >= MAX_KEPT {
            if let Some(index) = self.jobs.iter().position(|job| job.finished.is_some()) {
                self.jobs.remove(index);
            }
        }
        self.started.insert(id.clone());
        self.jobs.push(Job { id, run: Some(run), finished: None, heard: Instant::now() });
        Ok(json!({}))
    }

    /// Границы проверяет сервер: ноутбук не может их расширить.
    fn checked(&self, id: &str, command: &JsonValue) -> Result<Request, String> {
        let text = |name: &str| command[name].as_str().unwrap_or_default().to_owned();
        let folder = text("folder");
        if !self.settings.folders.contains(&folder) || !Path::new(&folder).is_dir() {
            return Err("Эта папка на сервере не разрешена. Выберите другую в настройках чата.".to_owned());
        }
        let access: ClaudeAccess =
            serde_json::from_value(command["access"].clone()).map_err(|_| "Неизвестный доступ.".to_owned())?;
        if access > self.settings.access {
            return Err(format!("Сервер разрешает не больше, чем «{}».", self.settings.access.title()));
        }
        Ok(Request {
            request_id: id.to_owned(),
            target_id: String::new(),
            chat_session: String::new(),
            prompt: text("prompt"),
            system: text("system"),
            folder,
            access,
            // Карта на сервере — не та, из которой пришло поручение.
            map: false,
            server: false,
        })
    }
}

/// Номера сессий попадают в командную строку, поэтому ничего, кроме номера, не проходит.
fn checked_start(start: &JsonValue, request: &Request) -> Result<Start, String> {
    let number = |name: &str| {
        let text = start[name].as_str().unwrap_or_default();
        let valid = !text.is_empty()
            && !text.starts_with('-')
            && text.chars().all(|sign| sign.is_ascii_alphanumeric() || sign == '-');
        valid.then(|| text.to_owned()).ok_or_else(|| "Неверный номер сессии.".to_owned())
    };
    Ok(match start["kind"].as_str() {
        Some("new") => Start::New,
        Some("continue") => Start::Continue(number("session")?),
        Some("branch") => Start::Branch(ClaudeStep {
            session: number("session")?,
            folder: request.folder.clone(),
            message: number("message")?,
        }),
        _ => return Err("Неизвестное начало работы.".to_owned()),
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::app::claude::link) fn host(folder: &str, access: ClaudeAccess) -> Host {
        Host {
            enabled: true,
            settings: Settings { folders: vec![folder.to_owned()], access, linked_device: String::new() },
            secret: Some(Secret::new().unwrap()),
            pairing_until: Some(Instant::now() + PAIRING),
            boot: "boot".to_owned(),
            ..Default::default()
        }
    }

    fn send(host: &mut Host, secret: &Secret, kind: Kind, command: JsonValue) -> Option<JsonValue> {
        let sent = secret.seal(kind, Side::Laptop, "1", &command).ok()?;
        let reply = host.answer(&serde_json::to_string(&sent).unwrap(), Err("нет ключа".to_owned()));
        secret.open(Side::Server, &serde_json::from_str(&reply).ok()?)
    }

    #[test]
    fn the_code_admits_one_laptop_once() {
        let mut host = host("C:\\", ClaudeAccess::Read);
        let code = host.secret.clone().unwrap();
        let pair = |device: [u8; 32]| json!({ "device": hex(&device) });
        // До закрепления рабочих ключей нет ни у кого.
        assert!(send(&mut host, &code, Kind::Work, json!({"op": "info"})).is_none());
        assert_eq!(send(&mut host, &code, Kind::Pair, pair([7; 32])), Some(json!({})));
        assert_eq!(send(&mut host, &code, Kind::Pair, pair([7; 32])), Some(json!({})));
        assert!(send(&mut host, &code, Kind::Pair, pair([8; 32])).is_none());
        let mine = code.with_device([7; 32]);
        assert_eq!(send(&mut host, &mine, Kind::Work, json!({"op": "info"})).unwrap()["boot"], "boot");
        let other = code.with_device([8; 32]);
        assert!(send(&mut host, &other, Kind::Work, json!({"op": "info"})).is_none());
        host.enabled = false;
        assert!(send(&mut host, &mine, Kind::Work, json!({"op": "info"})).is_none());
        assert_eq!(host.answer("мусор", Ok(None)), r#"{"denied":true}"#);
    }

    #[test]
    fn first_link_is_open_only_in_time_and_only_until_the_first_consent() {
        use crate::app::claude::link::handshake::{confirm, link};
        let folder = std::env::temp_dir().to_string_lossy().into_owned();
        let allowed = json!({ "folder": folder, "access": "read" });
        let mut host = Host::default();
        let start = |host: &mut Host, device: &str| link(|message| host.link_request(device, "Ноутбук", message));
        assert!(start(&mut host, "мой").is_err(), "сервер не разрешал связь");
        host.first_link_until = Some(Instant::now());
        assert!(start(&mut host, "мой").is_err(), "время вышло");

        host.wait_for_first_link();
        let linked = start(&mut host, "мой").unwrap();
        let consent = confirm(&linked.secret, &allowed).unwrap();
        let forged = confirm(&Secret::linked([1; 32], [2; 32]), &allowed).unwrap();
        assert!(host.link_request("мой", "", &forged).is_err(), "согласие придумал не ноутбук");
        assert!(host.link_request("чужой", "", &consent).is_err());
        assert_eq!(host.link_request("мой", "Ноутбук", &consent).unwrap()["waiting"], true);
        assert!(!host.enabled && host.settings.folders.is_empty(), "без ответа на сервере доступа нет");
        let shown = |host: &Host| host.asking().map(|asking| (asking.name.clone(), asking.number.clone()));
        assert_eq!(shown(&host), Some(("Ноутбук".to_owned(), linked.number.clone())));
        assert!(start(&mut host, "чужой").is_err(), "открытую просьбу нельзя подменить");
        assert!(host.link_request("чужой", "", &json!({ "step": "cancel" })).is_ok());
        assert_eq!(shown(&host).unwrap().1, linked.number);

        host.decide(false);
        assert!(!host.enabled && host.link_request("мой", "", &consent).is_err(), "на сервере отказали");
        let linked = start(&mut host, "мой").unwrap();
        let consent = confirm(&linked.secret, &allowed).unwrap();
        host.link_request("мой", "Ноутбук", &consent).unwrap();
        host.first_link_until = Some(Instant::now());
        host.decide(true);
        assert!(!host.enabled, "время вышло до ответа");

        host.wait_for_first_link();
        let linked = start(&mut host, "мой").unwrap();
        let consent = confirm(&linked.secret, &allowed).unwrap();
        host.link_request("мой", "Ноутбук", &consent).unwrap();
        host.decide(true);
        assert!(host.enabled);
        assert_eq!(host.link_request("мой", "", &consent), Ok(json!({})), "повтор после потерянного ответа");

        assert!(start(&mut host, "второй").is_err(), "второе устройство не войдёт");
        let mut wider = |folder: &str, access: &str| {
            send(&mut host, &linked.secret, Kind::Work, json!({"op": "allow", "boot": "", "folder": folder, "access": access})).unwrap()
        };
        assert!(wider("C:\\нет такой папки", "auto")["error"].is_string());
        assert_eq!(wider(&folder, "edit"), json!({}));
        assert_eq!((host.settings.access, host.settings.folders.len()), (ClaudeAccess::Edit, 1));
        host.turn_off();
        assert!(host.settings.linked_device.is_empty() && start(&mut host, "мой").is_err());
    }

    #[test]
    fn an_unused_code_does_not_block_the_account_link() {
        use crate::app::claude::link::handshake::{confirm, link};
        let folder = std::env::temp_dir().to_string_lossy().into_owned();
        let mut host = host(&folder, ClaudeAccess::Read);
        let code = host.secret.clone().unwrap();
        let start = |host: &mut Host| link(|message| host.link_request("мой", "Ноутбук", message));
        host.wait_for_first_link();
        let linked = start(&mut host).unwrap();
        let consent = confirm(&linked.secret, &json!({ "folder": folder, "access": "read" })).unwrap();
        host.link_request("мой", "Ноутбук", &consent).unwrap();
        assert!(host.asking().is_some());

        // Пока вопрос открыт, ноутбук подключился по коду: второй доступ не открывается.
        let mut other = super::tests::host(&folder, ClaudeAccess::Read);
        other.wait_for_first_link();
        let linked_other = start(&mut other).unwrap();
        let consent = confirm(&linked_other.secret, &json!({ "folder": folder, "access": "read" })).unwrap();
        other.link_request("мой", "Ноутбук", &consent).unwrap();
        other.secret = other.secret.map(|secret| secret.with_device([7; 32]));
        other.decide(true);
        assert!(other.settings.linked_device.is_empty() && other.secret.as_ref().unwrap().device == Some([7; 32]));
        assert!(start(&mut other).is_err());

        host.decide(true);
        assert!(host.taken() && host.settings.linked_device == "мой");
        assert!(send(&mut host, &code, Kind::Pair, json!({ "device": hex(&[7; 32]) })).is_none(), "прежний код больше не действует");
    }

    #[test]
    fn an_old_code_admits_nobody() {
        let mut host = host("C:\\", ClaudeAccess::Read);
        host.pairing_until = None;
        let code = host.secret.clone().unwrap();
        let reply = send(&mut host, &code, Kind::Pair, json!({ "device": hex(&[7; 32]) })).unwrap();
        assert!(reply["error"].as_str().unwrap().contains("устарел"));
        assert!(host.secret.unwrap().device.is_none());
    }

    #[test]
    fn the_server_keeps_its_own_limits() {
        let folder = std::env::temp_dir().to_string_lossy().into_owned();
        let mut host = host(&folder, ClaudeAccess::Edit);
        let error = |host: &mut Host, change: JsonValue| {
            let mut command = json!({
                "op": "start", "boot": "boot", "run": "r", "folder": folder, "access": "edit",
                "start": {"kind": "new"},
            });
            for (name, value) in change.as_object().unwrap() {
                command[name] = value.clone();
            }
            host.work(&command, Err("нет ключа".to_owned())).unwrap_err()
        };
        assert!(error(&mut host, json!({"boot": "old"})).contains("перезапустился"));
        assert!(error(&mut host, json!({"folder": "C:\\Windows"})).contains("не разрешена"));
        assert!(error(&mut host, json!({"access": "auto"})).contains("не больше"));
        let injected = json!({"start": {"kind": "continue", "session": "--dangerously-skip-permissions"}});
        assert!(error(&mut host, injected).contains("номер сессии"));
        assert_eq!(error(&mut host, json!({})), "нет ключа");
        assert_eq!(host.running(), 0);
    }
}

//! Сторона сервера: запускает свой Claude Code по просьбе закреплённого ноутбука.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use super::handshake::Waiting;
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
    /// Устройство аккаунта начало связь и ещё не раскрыло свой ключ.
    linking: Option<Waiting>,
    /// Имя связанного устройства и число сверки: показываются после новой связи.
    pub(super) linked: Option<(String, String)>,
    /// Меняется при каждом запуске Polygram: старую команду нельзя прислать повторно.
    boot: String,
    jobs: Vec<Job>,
    /// Уже начатые работы: перехваченную команду нельзя выполнить ещё раз.
    started: HashSet<String>,
    bridge: RelayBridge,
    pub(super) notice: String,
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
        self.linking = None;
        self.linked = None;
        let removed = match std::fs::remove_file(SETTINGS) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        };
        self.notice = removed.and(store::delete(store::HOST)).err().unwrap_or_default();
    }

    pub(super) fn new_code(&mut self, ctx: &egui::Context) {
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
                self.connect(ctx);
            }
            Err(error) => self.notice = error,
        }
    }

    /// Этот компьютер отмечен сервером в аккаунте: 15 минут принимает первую связь без кода.
    pub(super) fn wait_for_first_link(&mut self) {
        if self.secret.as_ref().is_some_and(|secret| secret.device.is_some()) {
            return;
        }
        self.bridge.stop();
        self.secret = None;
        self.enabled = true;
        self.save_settings();
        self.pairing_until = Some(Instant::now() + PAIRING);
    }

    /// Сообщение другого устройства того же аккаунта. Отправителя называет сервис аккаунта.
    pub(super) fn link_request(
        &mut self,
        ctx: &egui::Context,
        device: &str,
        name: &str,
        message: &JsonValue,
    ) -> Result<JsonValue, String> {
        if !self.enabled || self.secret.is_some() {
            return Err("Этот сервер уже связан или не принимает связь. Отключите прежний ноутбук на сервере.".to_owned());
        }
        if self.pairing_until.is_none_or(|until| until <= Instant::now()) {
            self.linking = None;
            return Err("Время первой связи вышло. Разрешите её на сервере ещё раз.".to_owned());
        }
        match message["step"].as_str() {
            Some("hello") => {
                let (waiting, reply) = Waiting::start(device, message)?;
                self.linking = Some(waiting);
                Ok(reply)
            }
            Some("key") => {
                let waiting = self.linking.take().ok_or("Связь не начата. Повторите на ноутбуке.")?;
                let linked = waiting.finish(device, message)?;
                store::save(store::HOST, &linked.secret.stored())?;
                self.secret = Some(linked.secret);
                self.pairing_until = None;
                self.linked = Some((name.to_owned(), linked.number));
                self.connect(ctx);
                Ok(json!({}))
            }
            _ => Err("Сервер не знает эту команду. Обновите на нём Polygram.".to_owned()),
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
            settings: Settings { folders: vec![folder.to_owned()], access },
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
    fn first_link_needs_no_code_but_only_once_and_only_in_time() {
        use crate::app::claude::link::handshake::link;
        let ctx = egui::Context::default();
        let mut host = Host::default();
        let try_link = |host: &mut Host, device: &str| link(|message| host.link_request(&ctx, device, "Ноутбук", message));
        assert!(try_link(&mut host, "мой").is_err(), "сервер не разрешал связь");

        host.wait_for_first_link();
        host.pairing_until = Some(Instant::now());
        assert!(try_link(&mut host, "мой").is_err(), "время вышло");

        host.wait_for_first_link();
        let linked = try_link(&mut host, "мой").unwrap();
        assert_eq!(host.linked, Some(("Ноутбук".to_owned(), linked.number)));
        assert_eq!((host.settings.access, host.settings.folders.len()), (ClaudeAccess::Read, 0));
        assert!(send(&mut host, &linked.secret, Kind::Work, json!({"op": "info"})).is_some());

        assert!(try_link(&mut host, "второй").is_err(), "второе устройство не войдёт");
        host.wait_for_first_link();
        assert!(host.secret.as_ref().is_some_and(|secret| *secret == linked.secret), "связь не сбрасывается");
        host.turn_off();
        assert!(try_link(&mut host, "мой").is_err());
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

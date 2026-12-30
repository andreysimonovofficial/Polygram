//! Сторона сервера: запускает свой Claude Code по просьбе устройств того же аккаунта.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use super::api::Device;
use super::client::Newcomer;
use super::files;
use super::secure::{give_key, random_id, Envelope, Secret, Side};
use super::store;
use crate::app::claude::approval::Decision;
use crate::app::claude::connections::Connections;
use crate::app::claude::run::{in_use, Event, Run};
use crate::app::claude::{
    has_place, named_files, own_folder, ClaudeAccess, ClaudeStep, Request, Start,
};
use crate::app::usage::Usage;

const SETTINGS: &str = "claude-server.json";
/// Готовые ответы, которые ещё не забрали. Они переживают перезапуск сервера.
const ANSWERS: &str = "claude-server-answers.json";
const MAX_KEPT: usize = 30;

/// Роль этого компьютера. Хранится на нём самом: из интернета сервером его не сделать.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Settings {
    pub(super) server: bool,
    /// Устройства, которым разрешено работать на этом сервере.
    pub(super) devices: Vec<String>,
    /// Первое устройство уже входило: следующее без владельца не войдёт, даже если первое отключили.
    met: bool,
    /// Агенты этого компьютера работают на нём самом: так решил человек.
    pub(super) here: bool,
    /// Сервер этого компьютера. Другой сервер сам его не заменит: чужой не должен получить задачи.
    pub(super) known: Option<Newcomer>,
    /// Связь версий 0.1.11 и 0.1.12: такой компьютер уже был сервером.
    #[serde(skip_serializing)]
    linked_device: String,
}

#[derive(Deserialize, Serialize)]
struct Job {
    id: String,
    device: String,
    #[serde(skip)]
    run: Option<Run>,
    finished: Option<JsonValue>,
}

#[derive(Default)]
pub(super) struct Host {
    connections: Connections,
    pub(super) settings: Settings,
    secrets: HashMap<String, Secret>,
    /// Новые компьютеры аккаунта, которых владелец ещё не узнал.
    pub(super) waiting: Vec<Newcomer>,
    /// Меняется при каждом запуске Polygram: старую команду нельзя прислать повторно.
    boot: String,
    jobs: Vec<Job>,
    /// Уже начатые работы: перехваченную команду нельзя выполнить ещё раз.
    started: HashSet<String>,
    pub(super) notice: String,
}

/// Выполняет команду о карте: сама карта хранится не здесь.
pub(super) type MapCommand<'a> = &'a mut dyn FnMut(&str, &JsonValue) -> Result<JsonValue, String>;

fn secret_name(device: &str) -> String {
    format!("DEVICE_FROM_{device}")
}

#[cfg(test)]
impl Host {
    pub(super) fn finish_for_tests(&mut self, id: &str, device: &str, finished: JsonValue) {
        self.jobs.push(Job {
            id: id.to_owned(),
            device: device.to_owned(),
            run: None,
            finished: Some(finished),
        });
    }
}

impl Host {
    pub(super) fn load(&mut self) {
        if let Ok(text) = std::fs::read_to_string(SETTINGS) {
            match serde_json::from_str(&text) {
                Ok(settings) => self.settings = settings,
                Err(_) => {
                    self.notice =
                        "Настройки устройств повреждены, отметьте сервер заново.".to_owned()
                }
            }
        }
        if !self.settings.linked_device.is_empty() {
            self.settings.linked_device.clear();
            self.settings.server = true;
            self.save();
        }
        if let Ok(text) = std::fs::read_to_string(ANSWERS) {
            self.jobs = serde_json::from_str(&text).unwrap_or_default();
        }
        self.new_boot();
    }

    /// Ноутбук может быть выключен, когда работа закончится.
    fn save_answers(&mut self) {
        if cfg!(test) {
            return;
        }
        let finished: Vec<_> = self
            .jobs
            .iter()
            .filter(|job| job.finished.is_some())
            .collect();
        let saved = serde_json::to_vec(&finished)
            .map_err(|error| error.to_string())
            .and_then(|data| std::fs::write(ANSWERS, data).map_err(|error| error.to_string()));
        if let Err(error) = saved {
            self.notice = format!("Готовые ответы не сохранены: {error}");
        }
    }

    fn new_boot(&mut self) {
        self.boot = random_id().unwrap_or_default();
        self.started.clear();
    }

    pub(super) fn save(&mut self) {
        // Тесты не создают файл в папке проекта.
        if cfg!(test) {
            return;
        }
        let saved = serde_json::to_vec_pretty(&self.settings)
            .map_err(|error| error.to_string())
            .and_then(|data| std::fs::write(SETTINGS, data).map_err(|error| error.to_string()));
        if let Err(error) = saved {
            self.notice = format!("Настройки устройств не сохранены: {error}");
        }
    }

    /// Галочка «Это сервер». Снятая сразу закрывает доступ и останавливает чужую работу.
    pub(super) fn set_server(&mut self, server: bool) {
        self.settings.server = server;
        if server {
            self.settings.met = false;
            self.settings.known = None;
            self.new_boot();
        } else {
            self.forget_devices(|_| true);
        }
        self.save();
    }

    fn forget_devices(&mut self, gone: impl Fn(&str) -> bool) {
        let kept = self.jobs.len();
        self.jobs.retain(|job| !gone(&job.device));
        if self.jobs.len() != kept {
            self.save_answers();
        }
        self.waiting.retain(|device| !gone(&device.id));
        let known: Vec<String> = self
            .secrets
            .keys()
            .chain(&self.settings.devices)
            .filter(|id| gone(id))
            .cloned()
            .collect();
        for id in known {
            self.secrets.remove(&id);
            if let Err(error) = store::delete(&secret_name(&id)) {
                self.notice = error;
            }
        }
        self.settings.devices.retain(|id| !gone(id));
    }

    /// Отключённое в аккаунте устройство сразу теряет доступ.
    pub(super) fn keep_only(&mut self, devices: &[Device]) {
        let gone = |id: &str| !devices.iter().any(|device| device.id == id);
        let before = self.settings.devices.len();
        self.forget_devices(gone);
        if self.settings.devices.len() != before {
            self.save();
        }
    }

    pub(super) fn approve(&mut self, id: &str) {
        if let Some(index) = self.waiting.iter().position(|device| device.id == id) {
            self.waiting.remove(index);
            self.settings.devices.push(id.to_owned());
            self.save();
        }
    }

    /// Сообщение другого устройства того же аккаунта. Отправителя называет сервис аккаунта.
    pub(super) fn request(
        &mut self,
        device: &str,
        name: &str,
        message: &JsonValue,
        key: Result<Option<String>, String>,
        map: MapCommand<'_>,
    ) -> JsonValue {
        if !self.settings.server || device.is_empty() {
            return json!({ "error": "Этот компьютер больше не сервер." });
        }
        match message["step"].as_str() {
            Some("hello") => self
                .hello(device, name, message)
                .unwrap_or_else(|error| json!({ "error": error })),
            Some("work") => {
                let Some((secret, id, command)) = self.unseal(device, message) else {
                    return json!({ "unknown": true });
                };
                let reply = if !self.allowed(device) {
                    json!({ "waiting": true })
                } else {
                    let result = match command["op"].as_str() {
                        Some(op) if op.starts_with("map") => map(device, &command),
                        op => {
                            let node = json!({ "op": "map_node", "map": command["map"], "node": command["node"] });
                            let on_map = op == Some("start") && map(device, &node).is_ok();
                            self.work(device, &command, key, on_map)
                        }
                    };
                    result.unwrap_or_else(|error| json!({ "error": error }))
                };
                match secret.seal(Side::Server, &id, &reply) {
                    Ok(sealed) => json!({ "sealed": sealed }),
                    Err(error) => json!({ "error": error }),
                }
            }
            _ => json!({ "error": "Обновите Polygram на обоих компьютерах." }),
        }
    }

    /// Согласие владельца — его галочка на этом компьютере. Первое устройство входит сразу,
    /// следующее владелец узнаёт сам: украденного входа в Google мало.
    fn hello(
        &mut self,
        device: &str,
        name: &str,
        message: &JsonValue,
    ) -> Result<JsonValue, String> {
        let (secret, reply) = give_key(message)?;
        store::save(&secret_name(device), &secret.stored())?;
        self.secrets.insert(device.to_owned(), secret);
        if !self.settings.met {
            self.settings.met = true;
            self.settings.devices.push(device.to_owned());
            self.save();
        }
        if !self.allowed(device) && !self.waiting.iter().any(|known| known.id == device) {
            self.waiting.push(Newcomer {
                id: device.to_owned(),
                name: name.to_owned(),
            });
        }
        Ok(reply)
    }

    fn allowed(&self, device: &str) -> bool {
        self.settings.devices.iter().any(|known| known == device)
    }

    /// Расшифрованная команда. `None` — ключ устройства неизвестен, ему нужно представиться заново.
    fn unseal(&mut self, device: &str, message: &JsonValue) -> Option<(Secret, String, JsonValue)> {
        if !self.allowed(device) && !self.waiting.iter().any(|known| known.id == device) {
            return None;
        }
        if !self.secrets.contains_key(device) {
            let secret = store::load(&secret_name(device))
                .as_deref()
                .and_then(Secret::from_stored)?;
            self.secrets.insert(device.to_owned(), secret);
        }
        let secret = self.secrets.get(device)?.clone();
        let envelope: Envelope = serde_json::from_value(message["sealed"].clone()).ok()?;
        let command = secret.open(Side::Asking, &envelope)?;
        Some((secret, envelope.id, command))
    }

    pub(super) fn running(&self) -> usize {
        self.jobs
            .iter()
            .filter(|job| job.finished.is_none())
            .count()
    }

    pub(super) fn advance(&mut self) {
        let mut finished = false;
        for job in &mut self.jobs {
            let Some(run) = &mut job.run else { continue };
            while let Some(event) = run.poll() {
                if let Event::Finished {
                    result,
                    session,
                    asked,
                } = event
                {
                    let (text, failed) = match result {
                        Ok(text) => (text, false),
                        Err(text) => (text, true),
                    };
                    // Ноутбук спросит эти файлы по номеру: других файлов сервера он не получит.
                    let made = if failed {
                        Vec::new()
                    } else {
                        named_files(&text, &run.request.written, Path::new(&run.request.folder))
                    };
                    let names: Vec<_> = made
                        .iter()
                        .map(|path| path.file_name().unwrap_or_default().to_string_lossy())
                        .collect();
                    job.finished = Some(json!({
                        "files": made, "names": names,
                        "text": text, "failed": failed, "session": session, "message": run.last_message, "asked": asked, "spent": run.total.cost,
                        "usage": run.total, "own": run.own, "plan": run.plan, "compacted": run.compacted,
                    }));
                    break;
                }
            }
            if job.finished.is_some() {
                job.run = None;
                finished = true;
            }
        }
        if finished {
            self.save_answers();
        }
    }

    fn work(
        &mut self,
        device: &str,
        command: &JsonValue,
        key: Result<Option<String>, String>,
        on_map: bool,
    ) -> Result<JsonValue, String> {
        let text = |name: &str| command[name].as_str().unwrap_or_default().to_owned();
        if text("op") == "info" {
            return Ok(json!({ "boot": self.boot, "waiting": self.waiting }));
        }
        if text("op") == "connections" {
            return Ok(match self.connections.for_device() {
                Some(Ok(known)) => json!(known),
                Some(Err(error)) => json!({ "failed": error }),
                None => json!({}),
            });
        }
        let id = text("run");
        // Спросить об ответе и остановить можно и после перезапуска: нового это не начинает.
        let harmless = matches!(text("op").as_str(), "poll" | "stop" | "file_get");
        if !harmless && (self.boot.is_empty() || text("boot") != self.boot) {
            return Err(
                "Polygram на сервере перезапустился, работа прервана. Отправьте сообщение ещё раз."
                    .to_owned(),
            );
        }
        match text("op").as_str() {
            "start" => self.start(device, id, command, key, on_map),
            "poll" => {
                self.advance();
                let job = self
                    .jobs
                    .iter()
                    .find(|job| job.id == id && job.device == device)
                    .ok_or("На сервере эта работа прервана.")?;
                Ok(json!({
                    "session": job.run.as_ref().map(|run| run.session.clone()),
                    "activity": job.run.as_ref().map(|run| run.activity.clone()),
                    "partial": job.run.as_ref().map(|run| run.partial.clone()),
                    "finished": job.finished,
                }))
            }
            "file_put" => files::receive(&id, command),
            "file_get" => {
                let job = self
                    .jobs
                    .iter()
                    .find(|job| job.id == id && job.device == device);
                files::give(job.and_then(|job| job.finished.as_ref()), command)
            }
            "stop" => {
                self.jobs.retain(|job| job.id != id || job.device != device);
                self.save_answers();
                Ok(json!({}))
            }
            "approve" => {
                self.approve(&text("device"));
                Ok(json!({}))
            }
            _ => Err("Сервер не знает эту команду. Обновите на нём Polygram.".to_owned()),
        }
    }

    fn start(
        &mut self,
        device: &str,
        id: String,
        command: &JsonValue,
        key: Result<Option<String>, String>,
        on_map: bool,
    ) -> Result<JsonValue, String> {
        // Повтор после обрыва связи не запускает работу второй раз.
        if self
            .jobs
            .iter()
            .any(|job| job.id == id && job.device == device)
        {
            return Ok(json!({}));
        }
        if self.started.contains(&id) {
            return Err("Эта работа уже закончена.".to_owned());
        }
        let request = checked(&id, command, on_map)?;
        let start = checked_start(&command["start"], &request)?;
        let own_work = |job: &&Job| job.run.as_ref().is_some_and(|run| !run.request.by_person());
        let full = !has_place(
            self.running(),
            self.jobs.iter().filter(own_work).count(),
            request.by_person(),
        );
        if full || in_use(&start) {
            return Ok(json!({ "busy": true }));
        }
        let key = if request.codex { None } else { key? };
        let run = Run::start(request, &start, key.as_deref())?;
        if self.jobs.len() >= MAX_KEPT {
            if let Some(index) = self.jobs.iter().position(|job| job.finished.is_some()) {
                self.jobs.remove(index);
            }
        }
        self.started.insert(id.clone());
        self.jobs.push(Job {
            id,
            device: device.to_owned(),
            run: Some(run),
            finished: None,
        });
        Ok(json!({}))
    }
}

/// Без папки работа идёт в обычной папке Polygram на сервере.
fn checked(id: &str, command: &JsonValue, on_map: bool) -> Result<Request, String> {
    let text = |name: &str| command[name].as_str().unwrap_or_default().to_owned();
    let folder = match text("folder") {
        folder if folder.is_empty() => own_folder(&text("own_folder"))?,
        folder if Path::new(&folder).is_absolute() && Path::new(&folder).is_dir() => folder,
        folder => {
            return Err(format!(
                "Папки «{folder}» на сервере нет. Измените её в настройках чата."
            ));
        }
    };
    let access: ClaudeAccess = serde_json::from_value(command["access"].clone())
        .map_err(|_| "Неизвестный доступ.".to_owned())?;
    let decision: Option<Decision> = serde_json::from_value(command["decision"].clone())
        .map_err(|_| "Неизвестный ответ человека.".to_owned())?;
    // Номер шага попадает в командную строку.
    let plain = |sign: char| sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_');
    if decision
        .as_ref()
        .is_some_and(|decision| decision.step.is_empty() || !decision.step.chars().all(plain))
    {
        return Err("Неверный номер шага.".to_owned());
    }
    let mut system = text("system");
    if !on_map {
        system.push_str(
            " Инструментов карты у тебя нет, результат отмечает человек или руководитель.",
        );
    }
    Ok(Request {
        request_id: id.to_owned(),
        target_id: text("node"),
        chat_session: text("session"),
        started: true,
        again: false,
        event_id: String::new(),
        prompt: text("prompt"),
        codex: command["codex"] == true,
        system,
        folder,
        from_user: command["from_user"] == true,
        access,
        autopilot: command["autopilot"] == true,
        allowed: serde_json::from_value(command["allowed"].clone()).unwrap_or_default(),
        connections: serde_json::from_value(command["connections"].clone()).unwrap_or_default(),
        skills_off: serde_json::from_value(command["skills_off"].clone()).unwrap_or_default(),
        written: Vec::new(),
        attached: Vec::new(),
        meeting: false,
        decision,
        budget: command["budget"].as_u64(),
        before: None,
        own_folder: String::new(),
        alone: command["alone"] == true,
        map: on_map,
        server: false,
        hop: command["hop"]
            .as_u64()
            .and_then(|hop| u8::try_from(hop).ok())
            .unwrap_or_default(),
    })
}

/// Номера сессий попадают в командную строку, поэтому ничего, кроме номера, не проходит.
fn checked_start(start: &JsonValue, request: &Request) -> Result<Start, String> {
    let number = |name: &str| {
        let text = start[name].as_str().unwrap_or_default();
        let valid = !text.is_empty()
            && !text.starts_with('-')
            && text
                .chars()
                .all(|sign| sign.is_ascii_alphanumeric() || sign == '-');
        valid
            .then(|| text.to_owned())
            .ok_or_else(|| "Неверный номер сессии.".to_owned())
    };
    Ok(match start["kind"].as_str() {
        Some("new") => Start::New,
        Some("continue") => Start::Continue(number("session")?),
        Some("branch") => Start::Branch(ClaudeStep {
            session: number("session")?,
            folder: request.folder.clone(),
            message: number("message")?,
            total: Usage::default(),
        }),
        _ => return Err("Неизвестное начало работы.".to_owned()),
    })
}

#[cfg(test)]
mod request_tests {
    use super::checked;
    use serde_json::json;

    #[test]
    fn remote_start_preserves_codex_executor() {
        let folder =
            std::env::temp_dir().join(format!("polygram-codex-server-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let request = checked(
            "remote-codex",
            &json!({
                "folder": folder,
                "access": "read",
                "codex": true,
                "prompt": "Inspect the project",
            }),
            false,
        )
        .unwrap();
        assert!(request.codex);
        assert_eq!(request.folder, folder.to_string_lossy());
        std::fs::remove_dir_all(folder).unwrap();
    }
}

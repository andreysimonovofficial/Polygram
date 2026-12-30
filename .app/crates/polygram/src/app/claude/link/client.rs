//! Поручает работу Claude Code на сервере и ждёт ответ.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value as JsonValue};

use super::secure::{random_id, Envelope, Secret, Side};
use crate::app::claude::approval::Step;
use crate::app::claude::connections::Inventory;
use crate::app::claude::run::Event;
use crate::app::claude::{Request, Start};
use crate::app::usage::Usage;

const POLL: Duration = Duration::from_millis(1500);
/// Сколько ждать связи, чтобы начать работу. Начатая ждёт ответа, пока её не остановят.
const PATIENCE: Duration = Duration::from_secs(3 * 60);

#[derive(Debug, PartialEq)]
pub(super) enum Failure {
    /// Сообщение не дошло: связь может восстановиться сама.
    Offline(String),
    Refused(String),
    /// Сервер не знает ключ этого устройства: нужен новый.
    Unknown,
    /// Устройство ещё не подтверждено владельцем.
    Waiting,
}

impl Failure {
    pub(super) fn text(self) -> String {
        match self {
            Self::Offline(text) | Self::Refused(text) => text,
            Self::Unknown => {
                "Связь с сервером обновляется. Отправьте сообщение ещё раз.".to_owned()
            }
            Self::Waiting => {
                "Подтвердите этот компьютер на другом своём устройстве: «Настройки → Устройства»."
                    .to_owned()
            }
        }
    }
}

/// Компьютер, который ждёт подтверждения владельца.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, serde::Serialize)]
pub(super) struct Newcomer {
    pub(super) id: String,
    pub(super) name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(super) struct ServerInfo {
    boot: String,
    pub(super) waiting: Vec<Newcomer>,
}

/// Доставляет сообщение серверу и возвращает его ответ.
pub(super) type Transport = Arc<dyn Fn(&JsonValue) -> Result<JsonValue, String> + Send + Sync>;

#[derive(Clone)]
pub(in crate::app::claude) struct Remote {
    secret: Secret,
    transport: Transport,
    /// Номер общей карты: по нему сервер узнаёт, что узел на его карте тот же.
    shared_map: String,
}

impl Remote {
    pub(super) fn new(secret: Secret, transport: Transport, shared_map: String) -> Self {
        Self {
            secret,
            transport,
            shared_map,
        }
    }

    pub(super) fn info(&self) -> Result<ServerInfo, Failure> {
        let info = self.call(&json!({ "op": "info" }))?;
        serde_json::from_value(info).map_err(|_| {
            Failure::Refused("Сервер ответил непонятно. Обновите на нём Polygram.".to_owned())
        })
    }

    /// Плагины и навыки Claude на сервере; `None` — сервер ещё спрашивает.
    pub(in crate::app::claude) fn connections(&self) -> Result<Option<Inventory>, String> {
        let reply = self
            .call(&json!({ "op": "connections" }))
            .map_err(Failure::text)?;
        if let Some(error) = reply["failed"].as_str() {
            return Err(error.to_owned());
        }
        Ok(reply["list"]
            .is_array()
            .then(|| serde_json::from_value(reply).unwrap_or_default()))
    }

    /// Владелец узнал свой новый компьютер.
    pub(super) fn approve(&self, id: &str) -> Result<ServerInfo, Failure> {
        let boot = self.info()?.boot;
        self.call(&json!({ "op": "approve", "boot": boot, "device": id }))?;
        self.info()
    }

    /// Команда о карте. Содержание разбирает `map.rs`.
    pub(super) fn map(&self, command: JsonValue) -> Result<JsonValue, Failure> {
        self.call(&command)
    }

    fn call(&self, command: &JsonValue) -> Result<JsonValue, Failure> {
        let id = random_id().map_err(Failure::Refused)?;
        let sealed = self
            .secret
            .seal(Side::Asking, &id, command)
            .map_err(Failure::Refused)?;
        let reply = (self.transport)(&json!({ "step": "work", "sealed": sealed }))
            .map_err(Failure::Offline)?;
        if reply["unknown"] == true {
            return Err(Failure::Unknown);
        }
        if let Some(error) = reply["error"].as_str() {
            return Err(Failure::Refused(error.to_owned()));
        }
        let reply = serde_json::from_value::<Envelope>(reply["sealed"].clone())
            .ok()
            .filter(|reply| reply.id == id)
            .and_then(|reply| self.secret.open(Side::Server, &reply))
            .ok_or_else(|| Failure::Refused("Ответ пришёл не от сервера и отброшен.".to_owned()))?;
        if reply["waiting"] == true {
            return Err(Failure::Waiting);
        }
        match reply["error"].as_str() {
            Some(error) => Err(Failure::Refused(error.to_owned())),
            None => Ok(reply),
        }
    }

    /// Повторяет при обрыве связи. `None` — работу остановили здесь.
    pub(super) fn insist(
        &self,
        stopped: &AtomicBool,
        command: &JsonValue,
        events: Option<&Sender<Event>>,
    ) -> Result<Option<JsonValue>, String> {
        let started = Instant::now();
        loop {
            if stopped.load(Ordering::Relaxed) {
                return Ok(None);
            }
            match self.call(command) {
                Ok(reply) if reply["busy"] == true => {}
                Ok(reply) => return Ok(Some(reply)),
                Err(Failure::Offline(_)) if events.is_some() || started.elapsed() < PATIENCE => {
                    if let Some(events) = events {
                        let _ = events.send(Event::Activity(
                            "ждёт связи с сервером, работа там продолжается".to_owned(),
                        ));
                    }
                }
                Err(error) => return Err(error.text()),
            }
            std::thread::sleep(POLL);
        }
    }

    /// Ведёт одну работу до ответа. Сообщения те же, что у Claude Code на этом компьютере.
    pub(in crate::app::claude) fn work(
        &self,
        request: &Request,
        start: Option<&Start>,
        stopped: &AtomicBool,
        events: &Sender<Event>,
    ) {
        let run = request.request_id.clone();
        let result = self.follow(request, start, stopped, events, &run);
        if stopped.load(Ordering::Relaxed) {
            let _ = self.call(&json!({ "op": "stop", "run": run }));
            return;
        }
        if let Err(error) = result {
            let _ = events.send(Event::Finished {
                result: Err(format!("Сервер: {error}")),
                session: String::new(),
                asked: None,
            });
        }
    }

    fn follow(
        &self,
        request: &Request,
        start: Option<&Start>,
        stopped: &AtomicBool,
        events: &Sender<Event>,
        run: &str,
    ) -> Result<(), String> {
        let _ = events.send(Event::Activity("подключается к серверу".to_owned()));
        if let Some(start) = start {
            let Some(info) = self.insist(stopped, &json!({ "op": "info" }), None)? else {
                return Ok(());
            };
            let Some(prompt) = self.bring(request, &info["boot"], stopped, events)? else {
                return Ok(());
            };
            let start = match start {
                Start::New => json!({ "kind": "new" }),
                Start::Continue(session) => json!({ "kind": "continue", "session": session }),
                Start::Branch(step) => {
                    json!({ "kind": "branch", "session": step.session, "message": step.message })
                }
            };
            let command = json!({
                "op": "start", "boot": info["boot"], "run": run, "prompt": prompt, "system": request.system,
                "codex": request.codex,
                "folder": request.folder, "access": request.access, "start": start,
                "map": if request.map { self.shared_map.as_str() } else { "" }, "node": request.target_id, "hop": request.hop,
                "autopilot": request.autopilot, "allowed": request.allowed, "connections": request.connections, "skills_off": request.skills_off, "decision": request.decision,
                "budget": request.budget, "own_folder": request.own_folder, "from_user": request.from_user,
                "alone": request.alone, "session": request.chat_session,
            });
            if self.insist(stopped, &command, None)?.is_none() {
                return Ok(());
            }
        }
        let mut session = String::new();
        loop {
            std::thread::sleep(POLL);
            let command = json!({ "op": "poll", "run": run });
            let Some(state) = self.insist(stopped, &command, Some(events))? else {
                return Ok(());
            };
            if let Some(known) = state["session"]
                .as_str()
                .filter(|known| !known.is_empty() && *known != session)
            {
                session = known.to_owned();
                let _ = events.send(Event::Session(session.clone()));
            }
            if let Some(activity) = state["activity"].as_str() {
                let _ = events.send(Event::Activity(format!("{activity} на сервере")));
            }
            // Прежние версии сервера части ответа не присылают.
            if let Some(text) = state["partial"].as_str() {
                let _ = events.send(Event::Text {
                    fresh: true,
                    text: text.to_owned(),
                });
            }
            let finished = &state["finished"];
            if finished.is_null() {
                continue;
            }
            let text = |name: &str| finished[name].as_str().unwrap_or_default().to_owned();
            let _ = events.send(Event::Message(text("message")));
            let result = if finished["failed"] == false {
                Ok(text("text"))
            } else {
                Err(format!("Сервер: {}", text("text")))
            };
            let files: Vec<String> =
                serde_json::from_value(finished["names"].clone()).unwrap_or_default();
            self.collect(request, &files, stopped, events)?;
            let asked = Step::from_json(&finished["asked"]);
            // Прежние версии сервера называют только цену.
            let usage = |name: &str| {
                serde_json::from_value::<Usage>(finished[name].clone()).unwrap_or_default()
            };
            let total = Usage {
                cost: finished["spent"].as_u64().unwrap_or_default(),
                ..usage("usage")
            };
            if finished["compacted"] == true {
                let _ = events.send(Event::Compacted);
            }
            let _ = events.send(Event::Plan(finished["plan"] == true));
            let _ = events.send(Event::Spent {
                total,
                own: usage("own"),
            });
            let _ = events.send(Event::Finished {
                result,
                session: text("session"),
                asked,
            });
            return Ok(());
        }
    }
}

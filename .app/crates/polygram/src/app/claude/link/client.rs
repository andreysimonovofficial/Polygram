//! Сторона ноутбука: поручает работу Claude Code на сервере и ждёт ответ.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value as JsonValue};

use super::secure::{hex, random, Envelope, Kind, Secret, Side};
use crate::app::claude::run::Event;
use crate::app::claude::{ClaudeAccess, Request, Start};

const ADDRESS: &str = "https://agent.polygram.id/mcp";
const POLL: Duration = Duration::from_millis(1500);
/// Короткий обрыв связи работу на сервере не прерывает.
const PATIENCE: Duration = Duration::from_secs(3 * 60);

#[derive(Debug, PartialEq)]
pub(super) enum Failure {
    /// Связь может восстановиться сама.
    Offline(String),
    Refused(String),
}

impl Failure {
    pub(super) fn text(self) -> String {
        match self {
            Self::Offline(text) | Self::Refused(text) => text,
        }
    }
}

/// Что сервер разрешает этому ноутбуку.
#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct ServerInfo {
    boot: String,
    pub(crate) folders: Vec<String>,
    pub(crate) access: ClaudeAccess,
}

/// Доставляет зашифрованное сообщение серверу и возвращает его ответ.
pub(super) type Transport = Arc<dyn Fn(&str, &str) -> Result<String, Failure> + Send + Sync>;

#[derive(Clone)]
pub(in crate::app::claude) struct Remote {
    secret: Secret,
    transport: Transport,
}

impl Remote {
    pub(super) fn new(secret: Secret) -> Self {
        Self { secret, transport: Arc::new(post) }
    }

    #[cfg(test)]
    pub(super) fn with_transport(secret: Secret, transport: Transport) -> Self {
        Self { secret, transport }
    }

    /// Закрепляет этот ноутбук за сервером и возвращает секрет, который больше никто не знает.
    pub(super) fn pair(&self) -> Result<Secret, String> {
        let device = random()?;
        // Повтор с тем же ключом безопасен: сервер мог закрепить ноутбук, а ответ потеряться.
        let mut result = Ok(JsonValue::Null);
        for _ in 0..3 {
            result = self.call(Kind::Pair, &json!({ "device": hex(&device) }));
            if !matches!(result, Err(Failure::Offline(_))) {
                break;
            }
            std::thread::sleep(POLL);
        }
        result.map_err(Failure::text)?;
        Ok(self.secret.with_device(device))
    }

    pub(super) fn info(&self) -> Result<ServerInfo, Failure> {
        let info = self.call(Kind::Work, &json!({ "op": "info" }))?;
        serde_json::from_value(info).map_err(|_| Failure::Refused("Сервер ответил непонятно. Обновите на нём Polygram.".to_owned()))
    }

    /// Передаёт серверу папку и доступ, которые человек подтвердил здесь.
    pub(super) fn allow(&self, allowed: &JsonValue) -> Result<(), Failure> {
        let mut command = allowed.clone();
        command["boot"] = self.call(Kind::Work, &json!({ "op": "info" }))?["boot"].clone();
        self.call(Kind::Work, &command).map(|_| ())
    }

    fn call(&self, kind: Kind, command: &JsonValue) -> Result<JsonValue, Failure> {
        let id = random::<16>().map(|bytes| hex(&bytes)).map_err(Failure::Refused)?;
        let sent = self.secret.seal(kind, Side::Laptop, &id, command).map_err(Failure::Refused)?;
        let body = serde_json::to_string(&sent).map_err(|error| Failure::Refused(error.to_string()))?;
        let reply = (self.transport)(&self.secret.route(), &body)?;
        let value: JsonValue = serde_json::from_str(&reply)
            .map_err(|_| Failure::Offline("Polygram на сервере не ответил.".to_owned()))?;
        if value["denied"] == true {
            return Err(Failure::Refused(
                "Сервер не принял ключ этого ноутбука. Создайте на сервере новый код и подключитесь заново.".to_owned(),
            ));
        }
        // Так отвечает сам ретранслятор, когда до сервера не дошло.
        if value.get("error").is_some() {
            return Err(Failure::Offline("Polygram на сервере не в сети. Откройте его на сервере.".to_owned()));
        }
        let reply = serde_json::from_value::<Envelope>(value)
            .ok()
            .filter(|reply| reply.id == id && reply.kind == kind)
            .and_then(|reply| self.secret.open(Side::Server, &reply))
            .ok_or_else(|| Failure::Refused("Ответ пришёл не от сервера и отброшен.".to_owned()))?;
        match reply["error"].as_str() {
            Some(error) => Err(Failure::Refused(error.to_owned())),
            None => Ok(reply),
        }
    }

    /// Повторяет при обрыве связи. `None` — работу остановили здесь.
    fn insist(&self, stopped: &AtomicBool, command: &JsonValue) -> Result<Option<JsonValue>, String> {
        let started = Instant::now();
        loop {
            if stopped.load(Ordering::Relaxed) {
                return Ok(None);
            }
            match self.call(Kind::Work, command) {
                Ok(reply) if reply["busy"] == true => {}
                Ok(reply) => return Ok(Some(reply)),
                Err(Failure::Offline(_)) if started.elapsed() < PATIENCE => {}
                Err(error) => return Err(error.text()),
            }
            std::thread::sleep(POLL);
        }
    }

    /// Ведёт одну работу до ответа. Сообщения те же, что у Claude Code на этом компьютере.
    pub(in crate::app::claude) fn work(&self, request: &Request, start: &Start, stopped: &AtomicBool, events: &Sender<Event>) {
        let run = request.request_id.clone();
        let mut boot = String::new();
        let result = self.follow(request, start, stopped, events, &run, &mut boot);
        if stopped.load(Ordering::Relaxed) {
            let _ = self.call(Kind::Work, &json!({ "op": "stop", "boot": boot, "run": run }));
            return;
        }
        if let Err(error) = result {
            let _ = events.send(Event::Finished { result: Err(format!("Сервер: {error}")), session: String::new() });
        }
    }

    fn follow(
        &self,
        request: &Request,
        start: &Start,
        stopped: &AtomicBool,
        events: &Sender<Event>,
        run: &str,
        boot: &mut String,
    ) -> Result<(), String> {
        let _ = events.send(Event::Activity("подключается к серверу".to_owned()));
        let Some(info) = self.insist(stopped, &json!({ "op": "info" }))? else { return Ok(()) };
        *boot = info["boot"].as_str().unwrap_or_default().to_owned();
        let start = match start {
            Start::New => json!({ "kind": "new" }),
            Start::Continue(session) => json!({ "kind": "continue", "session": session }),
            Start::Branch(step) => json!({ "kind": "branch", "session": step.session, "message": step.message }),
        };
        let command = json!({
            "op": "start", "boot": boot, "run": run, "prompt": request.prompt, "system": request.system,
            "folder": request.folder, "access": request.access, "start": start,
        });
        if self.insist(stopped, &command)?.is_none() {
            return Ok(());
        }
        loop {
            std::thread::sleep(POLL);
            let command = json!({ "op": "poll", "boot": boot, "run": run });
            let Some(state) = self.insist(stopped, &command)? else { return Ok(()) };
            if let Some(activity) = state["activity"].as_str() {
                let _ = events.send(Event::Activity(format!("{activity} на сервере")));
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
            let _ = events.send(Event::Finished { result, session: text("session") });
            return Ok(());
        }
    }
}

fn post(route: &str, body: &str) -> Result<String, Failure> {
    let answer = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(70))
        .redirects(0)
        .build()
        .post(ADDRESS)
        .set("Authorization", &format!("Bearer {route}"))
        .set("Content-Type", "application/json")
        .send_string(body);
    match answer {
        Ok(answer) => answer
            .into_string()
            .map_err(|error| Failure::Offline(format!("Ответ сервера не прочитан: {error}"))),
        Err(ureq::Error::Status(413, _)) => Err(Failure::Refused("Сообщение слишком длинное для отправки на сервер.".to_owned())),
        Err(ureq::Error::Status(status, _)) => Err(Failure::Offline(format!("Связь с сервером не удалась, код {status}."))),
        Err(ureq::Error::Transport(_)) => Err(Failure::Offline("Нет связи с agent.polygram.id. Проверьте интернет.".to_owned())),
    }
}

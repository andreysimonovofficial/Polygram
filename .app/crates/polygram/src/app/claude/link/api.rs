//! Запросы к сервису аккаунта `account.polygram.id` от имени этого устройства.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value as JsonValue};

pub(super) const ADDRESS: &str = "https://account.polygram.id";

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Failure {
    /// Владелец отключил это устройство.
    Removed,
    Other(String),
}

impl Failure {
    pub(super) fn text(self) -> String {
        match self {
            Self::Removed => "Это устройство отключено от аккаунта. Войдите снова.".to_owned(),
            Self::Other(text) => text,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, serde::Serialize)]
pub(crate) struct Device {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) server: bool,
    pub(crate) online: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(super) struct Listing {
    pub(super) email: String,
    pub(super) me: String,
    pub(super) devices: Vec<Device>,
    /// Владелец открыл Polygram свой Google Диск.
    #[serde(default)]
    pub(super) drive: bool,
}

type Transport = Arc<dyn Fn(&str, &JsonValue) -> Result<JsonValue, Failure> + Send + Sync>;

#[derive(Clone)]
pub(super) struct Api(Transport);

impl Api {
    pub(super) fn new(key: String) -> Self {
        Self(Arc::new(move |path, body| {
            post(&format!("/device/{path}"), Some(&key), body)
        }))
    }

    #[cfg(test)]
    pub(super) fn with_transport(transport: Transport) -> Self {
        Self(transport)
    }

    pub(super) fn list(&self) -> Result<Listing, Failure> {
        serde_json::from_value((self.0)("list", &json!({}))?).map_err(|_| {
            Failure::Other("Сервис аккаунта ответил непонятно. Обновите Polygram.".to_owned())
        })
    }

    pub(super) fn mark_server(&self, server: bool) -> Result<(), Failure> {
        (self.0)("update", &json!({ "server": server })).map(|_| ())
    }

    pub(super) fn remove(&self, id: &str) -> Result<(), Failure> {
        (self.0)("remove", &json!({ "id": id })).map(|_| ())
    }

    pub(super) fn call(&self, path: &str, body: &JsonValue) -> Result<JsonValue, Failure> {
        (self.0)(path, body)
    }

    pub(super) fn backup(&self, action: &str, body: &JsonValue) -> Result<JsonValue, Failure> {
        self.call(&format!("backup/{action}"), body)
    }

    /// Сообщение Polygram на другом устройстве и его ответ. Ошибка — сообщение не дошло.
    pub(super) fn send(&self, to: &str, message: &JsonValue) -> Result<JsonValue, String> {
        let answer = (self.0)("send", &json!({ "to": to, "body": message.to_string() }))
            .map_err(Failure::text)?;
        answer["body"]
            .as_str()
            .and_then(|body| serde_json::from_str(body).ok())
            .ok_or_else(|| {
                "Другое устройство ответило непонятно. Обновите на нём Polygram.".to_owned()
            })
    }
}

pub(super) fn post(path: &str, key: Option<&str>, body: &JsonValue) -> Result<JsonValue, Failure> {
    let mut request = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(70))
        .redirects(0)
        .build()
        .post(&format!("{ADDRESS}{path}"));
    if let Some(key) = key {
        request = request.set("Authorization", &format!("Bearer {key}"));
    }
    match request.send_json(body) {
        Ok(answer) => answer
            .into_json()
            .map_err(|_| Failure::Other("Сервис аккаунта ответил непонятно.".to_owned())),
        Err(ureq::Error::Status(401, _)) => Err(Failure::Removed),
        Err(ureq::Error::Status(503, _)) => Err(Failure::Other(
            "Это устройство не в сети. Откройте на нём Polygram.".to_owned(),
        )),
        Err(ureq::Error::Status(409, _)) => Err(Failure::Other(
            "В аккаунте уже 20 устройств. Отключите ненужное.".to_owned(),
        )),
        Err(ureq::Error::Status(status, _)) => Err(Failure::Other(format!(
            "Сервис аккаунта не принял запрос, код {status}."
        ))),
        Err(ureq::Error::Transport(_)) => Err(Failure::Other(
            "Соединение прервано. Проверьте интернет.".to_owned(),
        )),
    }
}

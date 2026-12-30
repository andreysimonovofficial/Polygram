//! Подключение MCP-процесса к локальному каналу запущенного Polygram.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value as JsonValue};

/// Параметры подключения, которые приложение записывает при запуске.
#[derive(Clone, Debug, Deserialize)]
pub struct Connection {
    pub host: String,
    pub port: u16,
    pub token: String,
}

/// Установленный мост подключается только к установленному Polygram:
/// его данные лежат в папке пользователя. Из репозитория пути прежние.
fn default_paths() -> Vec<PathBuf> {
    let installed = std::env::current_exe()
        .ok()
        .and_then(|path| Some(path.parent()?.join("installed.txt").is_file()))
        .unwrap_or(false);
    if installed {
        let data = std::env::var_os("POLYGRAM_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
                Some(home.join("Polygram").join("Данные"))
            });
        return data
            .map(|data| data.join("logs/mcp-connection.json"))
            .into_iter()
            .collect();
    }
    vec![
        PathBuf::from("logs/mcp-connection.json"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../logs/mcp-connection.json"),
    ]
}

/// Клиент локального канала управления живым приложением.
#[derive(Clone)]
pub struct BridgeClient {
    connection: Connection,
    agent: ureq::Agent,
}

impl BridgeClient {
    /// Читает параметры подключения из файла текущего экземпляра Polygram.
    pub fn discover() -> Result<Self, String> {
        let paths = match std::env::var_os("POLYGRAM_MCP_CONNECTION") {
            Some(path) => vec![PathBuf::from(path)],
            None => default_paths(),
        };
        let mut attempts = Vec::new();
        for path in paths {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    let connection = serde_json::from_str(&text).map_err(|error| {
                        format!("Invalid Polygram MCP connection file: {error}")
                    })?;
                    let agent = ureq::AgentBuilder::new()
                        .timeout(Duration::from_secs(35))
                        .build();
                    return Ok(Self { connection, agent });
                }
                Err(error) => attempts.push(format!("{}: {error}", path.display())),
            }
        }
        Err(format!(
            "Polygram MCP connection is unavailable. Start Polygram first. Tried: {}",
            attempts.join("; ")
        ))
    }

    /// Выполняет одну команду в UI-потоке приложения.
    pub fn call(&self, method: &str, mut params: JsonValue) -> Result<JsonValue, String> {
        let own = |name| std::env::var(name).ok();
        sign(
            &mut params,
            own("POLYGRAM_AGENT_NODE"),
            own("POLYGRAM_AGENT_HOP"),
            own("POLYGRAM_AGENT_SESSION"),
        );
        let url = format!(
            "http://{}:{}/rpc",
            self.connection.host, self.connection.port
        );
        let response = self
            .agent
            .post(&url)
            .set(
                "Authorization",
                &format!("Bearer {}", self.connection.token),
            )
            .set("Content-Type", "application/json")
            .send_json(json!({ "method": method, "params": params }));
        match response {
            Ok(response) => decode_response(response.into_json::<JsonValue>()),
            Err(ureq::Error::Status(_, response)) => {
                let message = response
                    .into_json::<JsonValue>()
                    .ok()
                    .and_then(|body| {
                        body.get("error")
                            .and_then(JsonValue::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| "Polygram rejected the MCP request".to_owned());
                Err(message)
            }
            Err(ureq::Error::Transport(error)) => Err(format!(
                "Polygram is not reachable through MCP: {error}. Restart Polygram and retry."
            )),
        }
    }

    /// Ждёт решения человека: иначе агент спрашивает снова и снова или просит разрешить ему паузу.
    pub fn wait_for_action(&self, params: JsonValue) -> Result<JsonValue, String> {
        let started = Instant::now();
        loop {
            let result = self.call("get_action_result", params.clone())?;
            if result["status"] != "pending" || started.elapsed() >= Duration::from_secs(25) {
                return Ok(result);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Ждёт завершения фонового обновления и возвращает санитизированный источник.
    pub fn wait_for_source(&self, source_id: &str) -> Result<JsonValue, String> {
        let started = Instant::now();
        loop {
            let source = self.call("get_source", json!({ "source_id": source_id }))?;
            let in_flight = source
                .get("in_flight")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            if !in_flight {
                self.call("save_workspace", json!({}))?;
                return Ok(source);
            }
            if started.elapsed() >= Duration::from_secs(30) {
                return Err(
                    "Source refresh did not finish within 30 seconds; inspect it with get_source"
                        .to_owned(),
                );
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Агента внутри Polygram подписывает приложение: по узлу оно ограничивает его комнатой,
/// а по сессии знает, куда вернуть ответ.
fn sign(
    params: &mut JsonValue,
    node: Option<String>,
    hop: Option<String>,
    session: Option<String>,
) {
    let Some(params) = params.as_object_mut() else {
        return;
    };
    params.remove("agent_node");
    params.remove("agent_hop");
    params.remove("agent_session");
    if let Some(node) = node {
        params.insert("agent_node".to_owned(), json!(node));
        params.insert(
            "agent_hop".to_owned(),
            json!(hop
                .and_then(|hop| hop.parse::<u8>().ok())
                .unwrap_or_default()),
        );
        params.insert(
            "agent_session".to_owned(),
            json!(session.unwrap_or_default()),
        );
    }
}

fn decode_response(response: Result<JsonValue, std::io::Error>) -> Result<JsonValue, String> {
    let body = response.map_err(|error| format!("Invalid Polygram response: {error}"))?;
    if let Some(error) = body.get("error").and_then(JsonValue::as_str) {
        return Err(error.to_owned());
    }
    body.get("result")
        .cloned()
        .ok_or_else(|| "Polygram response has no result".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_agent_cannot_choose_its_own_room() {
        let mut params = json!({ "agent_node": "чужой", "agent_hop": 0, "agent_session": "чужая", "text": "Да" });
        sign(
            &mut params,
            Some("205".to_owned()),
            Some("2".to_owned()),
            Some("s".to_owned()),
        );
        assert_eq!(
            params,
            json!({ "agent_node": "205", "agent_hop": 2, "agent_session": "s", "text": "Да" })
        );
        sign(&mut params, None, None, None);
        assert_eq!(params, json!({ "text": "Да" }));
    }

    #[test]
    fn response_errors_are_not_returned_as_successful_values() {
        assert_eq!(
            decode_response(Ok(json!({ "error": "invalid object" }))).unwrap_err(),
            "invalid object"
        );
        assert_eq!(
            decode_response(Ok(json!({ "result": { "ok": true } }))).unwrap(),
            json!({ "ok": true })
        );
    }
}

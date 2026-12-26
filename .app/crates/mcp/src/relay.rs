//! Связь агентов с этим Polygram через интернет без открытых портов и туннелей.
//!
//! Мост сам подключается к ретранслятору и выполняет команды, присланные с тем же
//! ключом. Решение описано в `docs/DECISIONS/ADR-012-personal-agent-access.md`.

use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::Request;
use futures_util::{SinkExt, StreamExt};
use rmcp::transport::StreamableHttpServerConfig;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, tower::StreamableHttpService,
};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest, protocol::CloseFrame};

use crate::{bridge::BridgeClient, server::PolygramMcp};

const DEFAULT_URL: &str = "wss://agent.polygram.id/host";
const ACCOUNT_URL: &str = "wss://account.polygram.id/device/connect";
const PING_INTERVAL: Duration = Duration::from_secs(20);
/// Молчание дольше двух проверок связи означает обрыв.
const SILENCE_LIMIT: Duration = Duration::from_secs(50);
const MAX_RETRY: Duration = Duration::from_secs(30);
const MAX_ANSWER: usize = 8 * 1024 * 1024;
/// Ретранслятор закрывает прежнее подключение этим кодом, когда с тем же ключом пришло новое.
const REPLACED: u16 = 4001;

type Service = StreamableHttpService<PolygramMcp, LocalSessionManager>;

/// Куда идут команды: к инструментам карты или, не читая, к связи с Claude Code.
enum Handler {
    Map(Box<Service>),
    ClaudeCode,
    /// Команды агентов — карте, сообщения других устройств — приложению.
    Account(Box<Service>),
}

/// Для чего приложение запустило мост.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Map,
    ClaudeCode,
    Account,
}

/// Команда агента в том виде, в каком её получил ретранслятор.
#[derive(Deserialize)]
struct Incoming {
    id: String,
    #[serde(default)]
    headers: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    body: String,
    /// Только у сервиса аккаунта: `map`, `device` или `changed`.
    #[serde(default)]
    kind: String,
    #[serde(default)]
    from: serde_json::Value,
}

#[derive(Debug, Serialize)]
struct Outgoing {
    id: String,
    status: u16,
    content_type: Option<String>,
    body: String,
}

enum Ended {
    Lost,
    Replaced,
}

/// Держит связь, пока работает запустивший мост Polygram. Состояние печатается строками.
pub async fn run(mode: Mode) -> anyhow::Result<()> {
    let key = std::env::var("POLYGRAM_RELAY_KEY")
        .map_err(|_| anyhow::anyhow!("POLYGRAM_RELAY_KEY is required"))?;
    let url = std::env::var("POLYGRAM_RELAY_URL").unwrap_or_else(|_| {
        if mode == Mode::Account { ACCOUNT_URL } else { DEFAULT_URL }.to_owned()
    });
    let local = url.starts_with("ws://127.0.0.1:");
    if !local && !url.starts_with("wss://") {
        return Err(anyhow::anyhow!("The relay must use wss://"));
    }
    tokio::select! {
        result = keep_connected(&url, &key, mode) => result,
        _ = parent_closed() => Ok(()),
    }
}

/// Polygram держит вход моста открытым: конец входа означает, что он закрылся.
async fn parent_closed() {
    let mut input = tokio::io::stdin();
    let mut buffer = [0_u8; 64];
    while matches!(input.read(&mut buffer).await, Ok(count) if count > 0) {}
}

async fn keep_connected(url: &str, key: &str, mode: Mode) -> anyhow::Result<()> {
    let handler = match mode {
        Mode::Map => Handler::Map(Box::new(service())),
        Mode::ClaudeCode => Handler::ClaudeCode,
        Mode::Account => Handler::Account(Box::new(service())),
    };
    let handler = Arc::new(handler);
    let mut retry = Duration::from_secs(1);
    loop {
        match connect(url, key, &handler, &mut retry).await {
            Ok(Ended::Replaced) => {
                println!("replaced");
                return Ok(());
            }
            Ok(Ended::Lost) => println!("offline"),
            Err(error) => {
                println!("offline");
                eprintln!("Relay: {error}");
            }
        }
        tokio::time::sleep(retry).await;
        retry = (retry * 2).min(MAX_RETRY);
    }
}

async fn connect(
    url: &str,
    key: &str,
    handler: &Arc<Handler>,
    retry: &mut Duration,
) -> anyhow::Result<Ended> {
    let mut request = url.into_client_request()?;
    request
        .headers_mut()
        .insert("Authorization", format!("Bearer {key}").parse()?);
    let (socket, _) = tokio::time::timeout(
        Duration::from_secs(20),
        tokio_tungstenite::connect_async(request),
    )
    .await??;
    println!("connected");
    *retry = Duration::from_secs(1);
    let (mut write, mut read) = socket.split();
    let (answers, mut ready) = tokio::sync::mpsc::channel::<String>(32);
    let mut ping = tokio::time::interval(PING_INTERVAL);
    let mut heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            message = read.next() => {
                heard = tokio::time::Instant::now();
                match message {
                    Some(Ok(Message::Text(text))) if text.as_str() != "pong" => {
                        if let Ok(incoming) = serde_json::from_str::<Incoming>(&text) {
                            let (handler, answers) = (handler.clone(), answers.clone());
                            tokio::spawn(async move {
                                let answer = answer(&handler, incoming).await;
                                if let Ok(text) = serde_json::to_string(&answer) {
                                    let _ = answers.send(text).await;
                                }
                            });
                        }
                    }
                    Some(Ok(Message::Close(frame))) => return Ok(ended(frame.as_ref())),
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error.into()),
                    None => return Ok(Ended::Lost),
                }
            }
            Some(text) = ready.recv() => write.send(Message::text(text)).await?,
            _ = ping.tick() => {
                if heard.elapsed() > SILENCE_LIMIT {
                    return Ok(Ended::Lost);
                }
                write.send(Message::text("ping")).await?;
            }
        }
    }
}

fn ended(frame: Option<&CloseFrame>) -> Ended {
    match frame {
        Some(frame) if u16::from(frame.code) == REPLACED => Ended::Replaced,
        _ => Ended::Lost,
    }
}

fn service() -> Service {
    StreamableHttpService::new(
        || Ok(PolygramMcp::new()),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_max_request_body_bytes(1024 * 1024),
    )
}

async fn answer(handler: &Handler, incoming: Incoming) -> Outgoing {
    let id = incoming.id.clone();
    let result = match handler {
        Handler::Map(service) => execute(service, incoming).await,
        Handler::ClaudeCode => {
            let params = serde_json::json!({ "body": incoming.body });
            pass_to_app(incoming.id, "claude_link", params).await
        }
        Handler::Account(service) if incoming.kind == "map" => execute(service, incoming).await,
        Handler::Account(_) => {
            let params = serde_json::json!({ "kind": incoming.kind, "from": incoming.from, "body": incoming.body });
            pass_to_app(incoming.id, "account_message", params).await
        }
    };
    match result {
        Ok(answer) => answer,
        Err(error) => Outgoing {
            id,
            status: 500,
            content_type: Some("text/plain; charset=utf-8".to_owned()),
            body: error.to_string(),
        },
    }
}

/// Мост отдаёт сообщение приложению и возвращает ответ, не заглядывая внутрь.
async fn pass_to_app(id: String, method: &'static str, params: serde_json::Value) -> anyhow::Result<Outgoing> {
    let result = tokio::task::spawn_blocking(move || BridgeClient::discover()?.call(method, params))
        .await?
        .map_err(anyhow::Error::msg)?;
    Ok(Outgoing {
        id,
        status: 200,
        content_type: Some("application/json".to_owned()),
        body: result["body"].as_str().unwrap_or_default().to_owned(),
    })
}

async fn execute(service: &Service, incoming: Incoming) -> anyhow::Result<Outgoing> {
    let mut request = Request::post("/mcp").header("host", "localhost");
    for (name, value) in &incoming.headers {
        if name != "host" {
            request = request.header(name, value);
        }
    }
    let response = service
        .handle(request.body(Body::from(incoming.body))?)
        .await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = to_bytes(Body::new(response.into_body()), MAX_ANSWER).await?;
    Ok(Outgoing {
        id: incoming.id,
        status,
        content_type,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn incoming(body: &str) -> Incoming {
        Incoming {
            id: "7".to_owned(),
            headers: [
                ("accept", "application/json, text/event-stream"),
                ("content-type", "application/json"),
                ("host", "agent.polygram.id"),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into(),
            body: body.to_owned(),
            kind: String::new(),
            from: serde_json::Value::Null,
        }
    }

    #[tokio::test]
    async fn relayed_request_reaches_the_same_tools() {
        let call = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
        let answer = answer(&Handler::Map(Box::new(service())), incoming(call)).await;
        assert_eq!((answer.id.as_str(), answer.status), ("7", 200), "{}", answer.body);
        assert!(answer.body.contains("update_metric"));
    }

    #[test]
    fn only_a_second_polygram_with_the_same_key_stops_reconnecting() {
        let frame = |code: u16| CloseFrame { code: code.into(), reason: "".into() };
        assert!(matches!(ended(Some(&frame(4001))), Ended::Replaced));
        assert!(matches!(ended(Some(&frame(1001))), Ended::Lost));
        assert!(matches!(ended(None), Ended::Lost));
    }
}

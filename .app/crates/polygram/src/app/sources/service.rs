//! Фоновые HTTP-запросы источников и преобразование JSON в плоский список значений.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value as JsonValue;

use super::buffer;
use super::catalog::Service;
use super::model::{
    redact_url_secrets, AuthMode, FetchOutcome, FetchPurpose, FetchedMetric, HttpMethod,
    SourceConfig,
};

const GOOGLE_OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// Запускает сетевые обращения вне UI-потока и возвращает ответы через канал.
pub struct SourceService {
    sender: Sender<FetchOutcome>,
    receiver: Receiver<FetchOutcome>,
    in_flight: HashSet<String>,
}

impl SourceService {
    /// Создаёт службу без активных запросов.
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver,
            in_flight: HashSet::new(),
        }
    }

    /// Проверяет, выполняется ли запрос для источника или черновика.
    pub fn is_in_flight(&self, source_id: &str) -> bool {
        self.in_flight.contains(source_id)
    }

    /// Запускает один запрос. Повторный запрос для того же ID не создаётся.
    pub fn fetch(&mut self, config: SourceConfig, purpose: FetchPurpose) -> bool {
        if !self.in_flight.insert(config.id.clone()) {
            return false;
        }
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let source_id = config.id.clone();
            let outcome = match fetch_json(&config) {
                Ok(metrics) => FetchOutcome::Success {
                    source_id,
                    purpose,
                    metrics,
                },
                Err(error) => FetchOutcome::Failure {
                    source_id,
                    purpose,
                    error,
                },
            };
            let _ = sender.send(outcome);
        });
        true
    }

    /// Забирает все завершённые ответы без блокировки интерфейса.
    pub fn poll(&mut self) -> Vec<FetchOutcome> {
        let mut outcomes = Vec::new();
        while let Ok(outcome) = self.receiver.try_recv() {
            self.in_flight.remove(outcome.source_id());
            outcomes.push(outcome);
        }
        outcomes
    }
}

impl Default for SourceService {
    fn default() -> Self {
        Self::new()
    }
}

fn fetch_json(config: &SourceConfig) -> Result<Vec<FetchedMetric>, String> {
    fetch_json_with_oauth_endpoint(config, GOOGLE_OAUTH_TOKEN_URL)
}

fn fetch_json_with_oauth_endpoint(
    config: &SourceConfig,
    oauth_token_url: &str,
) -> Result<Vec<FetchedMetric>, String> {
    let stored_secret = if config.auth_mode == AuthMode::None {
        String::new()
    } else if config.auth_secret_ref.is_empty() || !config.auth_token.trim().is_empty() {
        // Новый ключ проверяется раньше, чем заменит сохранённый.
        config.auth_token.clone()
    } else {
        crate::app::voice::key_store::load_source_secret(&config.auth_secret_ref)?
    };
    let secret = if config.auth_mode == AuthMode::OAuth2Refresh {
        refresh_oauth_access_token(config, &stored_secret, oauth_token_url)?
    } else {
        stored_secret.clone()
    };
    let url = if config.auth_mode == AuthMode::Query {
        append_query_parameter(&config.url, &config.auth_query, &secret)?
    } else {
        config.url.clone()
    };
    let service = Service::of(config);
    if matches!(service, Service::Buffer | Service::LinkedIn) {
        let only = (service == Service::LinkedIn).then_some("linkedin");
        return buffer::read(only, chrono::Utc::now(), |query| {
            let request = agent()
                .post(&config.url)
                .set("Authorization", &format!("Bearer {secret}"))
                .set("Content-Type", "application/json");
            answer(
                request.send_string(&serde_json::json!({ "query": query }).to_string()),
                &[&secret],
            )
        });
    }
    let agent = agent();
    let mut request = match config.method {
        HttpMethod::Get => agent.get(&url),
        HttpMethod::Post => agent.post(&url),
    };
    match config.auth_mode {
        AuthMode::None => {}
        AuthMode::Bearer => {
            if !secret.is_empty() {
                request = request.set("Authorization", &format!("Bearer {secret}"));
            }
        }
        AuthMode::Header => {
            if !config.auth_header.trim().is_empty() && !secret.is_empty() {
                request = request.set(config.auth_header.trim(), &secret);
            }
        }
        AuthMode::Query => {}
        AuthMode::OAuth2Refresh => {
            request = request.set("Authorization", &format!("Bearer {secret}"));
        }
    }
    let response = match config.method {
        HttpMethod::Get => request.call(),
        HttpMethod::Post => request.set("Content-Type", "application/json").send_string(
            if config.body.trim().is_empty() {
                "{}"
            } else {
                &config.body
            },
        ),
    };
    let found = service.read(&answer(response, &[&secret, &stored_secret])?)?;
    Ok(super::finder::name_values(config, found))
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build()
}

/// Ответ сервиса как JSON или понятная ошибка без секретов.
fn answer(
    response: Result<ureq::Response, ureq::Error>,
    secrets: &[&str],
) -> Result<JsonValue, String> {
    match response {
        Ok(response) => response
            .into_json()
            .map_err(|error| format!("ответ не является JSON: {error}")),
        Err(ureq::Error::Status(code, response)) => {
            Err(match response_error_detail(response, secrets) {
                Some(detail) => format!("источник вернул HTTP {code}: {detail}"),
                None => format!("источник вернул HTTP {code}"),
            })
        }
        Err(ureq::Error::Transport(error)) => {
            let message = redact_known_secrets(&error.to_string(), secrets);
            Err(format!(
                "ошибка соединения: {}",
                redact_url_secrets(&message)
            ))
        }
    }
}

#[derive(Deserialize)]
struct OAuthRefreshCredentials {
    #[serde(default)]
    client_secret: Option<String>,
    refresh_token: String,
}

fn refresh_oauth_access_token(
    config: &SourceConfig,
    stored_secret: &str,
    oauth_token_url: &str,
) -> Result<String, String> {
    if config.oauth_client_id.trim().is_empty() {
        return Err("Для OAuth 2.0 укажите OAuth client ID.".to_owned());
    }
    let credentials: OAuthRefreshCredentials =
        serde_json::from_str(stored_secret).map_err(|_| {
            "OAuth-секрет должен быть JSON с полями client_secret и refresh_token.".to_owned()
        })?;
    if credentials
        .client_secret
        .as_deref()
        .is_some_and(|secret| secret.trim().is_empty())
        || credentials.refresh_token.trim().is_empty()
    {
        return Err("OAuth-секрет должен содержать действующий refresh_token.".to_owned());
    }

    let mut fields = vec![
        ("grant_type", "refresh_token"),
        ("client_id", config.oauth_client_id.trim()),
        ("refresh_token", credentials.refresh_token.trim()),
    ];
    if let Some(client_secret) = credentials
        .client_secret
        .as_deref()
        .filter(|secret| !secret.trim().is_empty())
    {
        fields.push(("client_secret", client_secret.trim()));
    }
    if !config.oauth_scope.trim().is_empty() {
        fields.push(("scope", config.oauth_scope.trim()));
    }
    let body = fields
        .iter()
        .map(|(name, value)| {
            format!(
                "{}={}",
                percent_encode_query_component(name),
                percent_encode_query_component(value)
            )
        })
        .collect::<Vec<_>>()
        .join("&");
    let sensitive_values = [
        credentials.client_secret.as_deref().unwrap_or_default(),
        credentials.refresh_token.as_str(),
    ];
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build();
    let response = agent
        .post(oauth_token_url)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body);
    let response = match response {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => {
            let detail = response_error_detail(response, &sensitive_values);
            return Err(match detail {
                Some(detail) => format!("OAuth token endpoint вернул HTTP {code}: {detail}"),
                None => format!("OAuth token endpoint вернул HTTP {code}"),
            });
        }
        Err(ureq::Error::Transport(error)) => {
            let message = redact_known_secrets(&error.to_string(), &sensitive_values);
            return Err(format!(
                "ошибка OAuth-соединения: {}",
                redact_url_secrets(&message)
            ));
        }
    };
    let response = response
        .into_json::<JsonValue>()
        .map_err(|_| "OAuth token endpoint вернул некорректный JSON.".to_owned())?;
    response
        .get("access_token")
        .and_then(JsonValue::as_str)
        .filter(|token| !token.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "OAuth token endpoint не вернул access_token.".to_owned())
}

pub(super) fn response_error_detail(response: ureq::Response, secrets: &[&str]) -> Option<String> {
    let body = response.into_json::<JsonValue>().ok()?;
    let error = body.get("error");
    let message = error
        .and_then(|error| error.get("message"))
        .and_then(JsonValue::as_str)
        .or_else(|| body.get("error_description").and_then(JsonValue::as_str));
    let status = error
        .and_then(|error| error.get("status"))
        .and_then(JsonValue::as_str)
        .or_else(|| error.and_then(JsonValue::as_str));
    let detail = match (status, message) {
        (Some(status), Some(message)) => format!("{status}: {message}"),
        (Some(status), None) => status.to_owned(),
        (None, Some(message)) => message.to_owned(),
        (None, None) => return None,
    };
    let detail = redact_known_secrets(&detail, secrets);
    let detail = redact_url_secrets(&detail);
    let detail = detail
        .chars()
        .filter(|character| !character.is_control())
        .take(500)
        .collect::<String>();
    (!detail.is_empty()).then_some(detail)
}

fn redact_known_secrets(message: &str, secrets: &[&str]) -> String {
    secrets.iter().fold(message.to_owned(), |message, secret| {
        if secret.is_empty() {
            message
        } else {
            message.replace(secret, "••••")
        }
    })
}

fn append_query_parameter(url: &str, name: &str, value: &str) -> Result<String, String> {
    if name.trim().is_empty() {
        return Err("Не задано имя query-параметра авторизации.".to_owned());
    }
    let (base, fragment) = url
        .split_once('#')
        .map(|(base, fragment)| (base, Some(fragment)))
        .unwrap_or((url, None));
    let separator = if base.contains('?') {
        if base.ends_with('?') || base.ends_with('&') {
            ""
        } else {
            "&"
        }
    } else {
        "?"
    };
    let query = format!(
        "{separator}{}={}",
        percent_encode_query_component(name.trim()),
        percent_encode_query_component(value)
    );
    Ok(match fragment {
        Some(fragment) => format!("{base}{query}#{fragment}"),
        None => format!("{base}{query}"),
    })
}

pub(super) fn percent_encode_query_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Раскрывает объекты и массивы, сохраняя JSON-путь каждого скалярного значения.
pub(super) fn flatten_json(value: &JsonValue, path: &str, output: &mut Vec<FetchedMetric>) {
    const MAX_METRICS: usize = 1_000;
    if output.len() >= MAX_METRICS {
        return;
    }
    if let Some(object) = value.as_object() {
        if flatten_metric_table(object, path, output, MAX_METRICS) {
            return;
        }
    }
    match value {
        JsonValue::Object(object) => {
            for (key, child) in object {
                let child_path = format!("{path}.{key}");
                flatten_json(child, &child_path, output);
            }
        }
        JsonValue::Array(array) => {
            for (index, child) in array.iter().enumerate() {
                let child_path = format!("{path}[{index}]");
                flatten_json(child, &child_path, output);
            }
        }
        JsonValue::Null => {}
        _ => output.push(FetchedMetric {
            path: path.to_owned(),
            name: metric_name(path),
            value: value.clone(),
            ..Default::default()
        }),
    }
}

fn flatten_metric_table(
    object: &serde_json::Map<String, JsonValue>,
    path: &str,
    output: &mut Vec<FetchedMetric>,
    max_metrics: usize,
) -> bool {
    let Some(metric_headers) = object.get("metricHeaders").and_then(JsonValue::as_array) else {
        return false;
    };
    // GA4 runReport опускает `rows`, когда за период нет данных: это пустая таблица, а не
    // «не таблица». Иначе показатели теряются и остаются только kind/metadata.
    let rows = match object.get("rows") {
        Some(rows) => match rows.as_array() {
            Some(rows) => rows.as_slice(),
            None => return false,
        },
        None => &[],
    };
    let dimension_headers = object
        .get("dimensionHeaders")
        .and_then(JsonValue::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();

    if rows.is_empty() && dimension_headers.is_empty() {
        for header in metric_headers {
            if output.len() >= max_metrics {
                break;
            }
            let Some(name) = header.get("name").and_then(JsonValue::as_str) else {
                continue;
            };
            output.push(FetchedMetric {
                path: format!("{path}.{name}"),
                name: name.to_owned(),
                value: JsonValue::from(0),
                ..Default::default()
            });
        }
        return true;
    }

    for row in rows {
        let Some(metric_values) = row.get("metricValues").and_then(JsonValue::as_array) else {
            continue;
        };
        let dimension_values = row
            .get("dimensionValues")
            .and_then(JsonValue::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let dimension_path = dimension_values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let name = dimension_headers
                    .get(index)
                    .and_then(|header| header.get("name"))
                    .and_then(JsonValue::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("dimension{index}"));
                let value = value
                    .get("value")
                    .and_then(JsonValue::as_str)
                    .unwrap_or_default();
                let value = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned());
                format!("{name}={value}")
            })
            .collect::<Vec<_>>()
            .join(".");

        for (index, value) in metric_values.iter().enumerate() {
            if output.len() >= max_metrics {
                return true;
            }
            let Some(name) = metric_headers
                .get(index)
                .and_then(|header| header.get("name"))
                .and_then(JsonValue::as_str)
            else {
                continue;
            };
            let metric_path = if dimension_path.is_empty() {
                format!("{path}.{name}")
            } else {
                format!("{path}.{dimension_path}.{name}")
            };
            let value = value
                .get("value")
                .map(numeric_json_value)
                .unwrap_or(JsonValue::Null);
            output.push(FetchedMetric {
                path: metric_path,
                name: name.to_owned(),
                unit: String::new(),
                value,
            });
        }
    }
    true
}

fn numeric_json_value(value: &JsonValue) -> JsonValue {
    let Some(text) = value.as_str() else {
        return value.clone();
    };
    if let Ok(integer) = text.parse::<i64>() {
        return JsonValue::from(integer);
    }
    text.parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map(JsonValue::Number)
        .unwrap_or_else(|| value.clone())
}

fn metric_name(path: &str) -> String {
    let tail = path.rsplit('.').next().unwrap_or(path);
    tail.replace('_', " ").replace('-', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read_http_request(stream: &mut std::net::TcpStream) -> String {
        use std::io::Read;
        let mut request = Vec::new();
        let mut buffer = [0_u8; 1024];
        loop {
            let count = stream.read(&mut buffer).expect("read HTTP request");
            if count == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..count]);
            if let Some(header_end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&request[..header_end]);
                let content_length = headers.lines().find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                });
                if request.len() >= header_end + 4 + content_length.unwrap_or_default() {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&request).into_owned()
    }

    #[test]
    fn local_json_source_returns_metrics_and_auth_header() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local server");
        let address = listener.local_addr().expect("local address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let mut buffer = [0_u8; 4096];
            let count = stream.read(&mut buffer).expect("read request");
            let request = String::from_utf8_lossy(&buffer[..count]);
            assert!(request.to_lowercase().contains("x-token: test-secret"));
            let body = r#"{"balance":12345,"active":true}"#;
            let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            stream
                .write_all(response.as_bytes())
                .expect("write response");
        });
        let mut config = SourceConfig::new();
        config.url = format!("http://{address}/client/statement");
        config.auth_mode = AuthMode::Header;
        config.auth_header = "X-Token".to_owned();
        config.auth_token = "test-secret".to_owned();
        let metrics = fetch_json(&config).expect("fetch local JSON");
        assert!(metrics
            .iter()
            .any(|metric| metric.path == "$.balance" && metric.value == json!(12_345)));
        assert!(metrics
            .iter()
            .any(|metric| metric.path == "$.active" && metric.value == json!(true)));
        server.join().expect("join local server");
    }

    #[test]
    fn query_auth_escapes_secret_and_keeps_it_out_of_source_config_json() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local server");
        let address = listener.local_addr().expect("local address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let mut buffer = [0_u8; 4096];
            let count = stream.read(&mut buffer).expect("read request");
            let request = String::from_utf8_lossy(&buffer[..count]);
            assert!(request.starts_with("GET /metrics?key=secret%2F%2Bvalue "));
            let body = r#"{"ok":true}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("write response");
        });
        let mut config = SourceConfig::new();
        config.url = format!("http://{address}/metrics");
        config.auth_mode = AuthMode::Query;
        config.auth_query = "key".to_owned();
        config.auth_token = "secret/+value".to_owned();
        fetch_json(&config).expect("fetch query-authenticated JSON");
        assert!(!serde_json::to_string(&config)
            .expect("serialize source config")
            .contains("secret/+value"));
        let debug = format!("{config:?}");
        assert!(!debug.contains("secret/+value"));
        assert!(debug.contains("has_auth_token: true"));
        server.join().expect("join local server");
    }

    #[test]
    fn http_error_details_are_shown_without_leaking_auth_secret() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local server");
        let address = listener.local_addr().expect("local address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let mut buffer = [0_u8; 4096];
            let _ = stream.read(&mut buffer).expect("read request");
            let body = r#"{"error":{"code":400,"message":"Invalid API key test-secret","status":"INVALID_ARGUMENT"}}"#;
            let response = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("write response");
        });
        let mut config = SourceConfig::new();
        config.url = format!("http://{address}/events:report");
        config.auth_mode = AuthMode::Bearer;
        config.auth_token = "test-secret".to_owned();

        let error = fetch_json(&config).expect_err("HTTP error should be reported");

        assert!(error.contains("HTTP 400"));
        assert!(error.contains("INVALID_ARGUMENT"));
        assert!(error.contains("Invalid API key ••••"));
        assert!(!error.contains("test-secret"));
        server.join().expect("join local server");
    }

    #[test]
    fn oauth_refresh_exchange_authenticates_post_json_request() {
        use std::io::{Read, Write};

        let token_listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind token server");
        let token_address = token_listener.local_addr().expect("token server address");
        let token_server = std::thread::spawn(move || {
            let (mut stream, _) = token_listener.accept().expect("accept token request");
            let request = read_http_request(&mut stream);
            assert!(request.starts_with("POST /token "));
            assert!(request.contains("grant_type=refresh_token"));
            assert!(request.contains("client_id=client-id"));
            assert!(request.contains("client_secret=client%2Fsecret"));
            assert!(request.contains("refresh_token=refresh%2Btoken"));
            assert!(request.contains("scope=analytics.readonly"));
            let body = r#"{"access_token":"short-lived-access-token","expires_in":3600}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("write token response");
        });

        let data_listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind data server");
        let data_address = data_listener.local_addr().expect("data server address");
        let data_server = std::thread::spawn(move || {
            let (mut stream, _) = data_listener.accept().expect("accept data request");
            let request = read_http_request(&mut stream);
            assert!(request.starts_with("POST /report "));
            assert!(request
                .to_ascii_lowercase()
                .contains("authorization: bearer short-lived-access-token"));
            assert!(request.contains(r#""metrics":[{"name":"sessions"}]"#));
            let body = r#"{"metricHeaders":[{"name":"sessions","type":"TYPE_INTEGER"}],"rows":[{"metricValues":[{"value":"42"}]}]}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("write data response");
        });

        let mut config = SourceConfig::new();
        config.url = format!("http://{data_address}/report");
        config.method = HttpMethod::Post;
        config.body = r#"{"metrics":[{"name":"sessions"}]}"#.to_owned();
        config.auth_mode = AuthMode::OAuth2Refresh;
        config.oauth_client_id = "client-id".to_owned();
        config.oauth_scope = "analytics.readonly".to_owned();
        config.auth_token = json!({
            "client_secret": "client/secret",
            "refresh_token": "refresh+token"
        })
        .to_string();

        let metrics =
            fetch_json_with_oauth_endpoint(&config, &format!("http://{token_address}/token"))
                .expect("fetch OAuth-authenticated JSON");
        let serialized = serde_json::to_string(&config).expect("serialize source config");

        assert!(metrics.iter().any(|metric| metric.path == "$.sessions"
            && metric.name == "sessions"
            && metric.value == json!(42)));
        assert!(!serialized.contains("client/secret"));
        assert!(!serialized.contains("refresh+token"));
        token_server.join().expect("join token server");
        data_server.join().expect("join data server");
    }

    #[test]
    fn oauth_refresh_supports_public_desktop_credentials() {
        use std::io::Write;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind token endpoint");
        let address = listener.local_addr().expect("token endpoint address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept token request");
            let request = read_http_request(&mut stream);
            assert!(request.contains("grant_type=refresh_token"));
            assert!(request.contains("client_id=desktop-client"));
            assert!(request.contains("refresh_token=refresh-token"));
            assert!(!request.contains("client_secret"));
            let body = r#"{"access_token":"access-token","expires_in":3600}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("write token response");
        });

        let mut config = SourceConfig::new();
        config.oauth_client_id = "desktop-client".to_owned();
        config.auth_mode = AuthMode::OAuth2Refresh;
        config.auth_token = json!({"refresh_token": "refresh-token"}).to_string();
        let access_token = refresh_oauth_access_token(
            &config,
            &config.auth_token,
            &format!("http://{address}/token"),
        )
        .expect("refresh public desktop credential");

        assert_eq!(access_token, "access-token");
        server.join().expect("join token server");
    }

    #[test]
    fn metric_table_maps_header_names_to_numeric_values() {
        let value = json!({
            "dimensionHeaders": [{"name": "date"}],
            "metricHeaders": [
                {"name": "sessions", "type": "TYPE_INTEGER"},
                {"name": "totalUsers", "type": "TYPE_INTEGER"}
            ],
            "rows": [{
                "dimensionValues": [{"value": "20261220"}],
                "metricValues": [{"value": "12"}, {"value": "8"}]
            }]
        });
        let mut metrics = Vec::new();

        flatten_json(&value, "$", &mut metrics);

        assert!(metrics.iter().any(|metric| {
            metric.path == "$.date=\"20261220\".sessions"
                && metric.name == "sessions"
                && metric.value == json!(12)
        }));
        assert!(metrics.iter().any(|metric| {
            metric.path == "$.date=\"20261220\".totalUsers"
                && metric.name == "totalUsers"
                && metric.value == json!(8)
        }));
    }

    #[test]
    fn metric_table_without_rows_reports_zero_metrics() {
        // Так GA4 отвечает, когда за период нет ни одного события.
        let value = json!({
            "metricHeaders": [
                {"name": "sessions", "type": "TYPE_INTEGER"},
                {"name": "totalUsers", "type": "TYPE_INTEGER"},
                {"name": "screenPageViews", "type": "TYPE_INTEGER"}
            ],
            "metadata": {"currencyCode": "USD", "timeZone": "Etc/GMT-3"},
            "kind": "analyticsData#runReport"
        });
        let mut metrics = Vec::new();

        flatten_json(&value, "$", &mut metrics);

        for name in ["sessions", "totalUsers", "screenPageViews"] {
            assert!(metrics.iter().any(|metric| {
                metric.path == format!("$.{name}")
                    && metric.name == name
                    && metric.value == json!(0)
            }));
        }
        assert!(!metrics.iter().any(|metric| metric.path.contains("kind")));
    }

    #[test]
    fn flattening_preserves_nested_paths_and_skips_null() {
        let value = json!({
            "items": [{"subscriberCount": 42, "hidden": null}],
            "pageInfo": {"totalResults": 1},
            "active": true
        });
        let mut metrics = Vec::new();
        flatten_json(&value, "$", &mut metrics);
        assert!(
            metrics
                .iter()
                .any(|metric| metric.path == "$.items[0].subscriberCount"
                    && metric.value == json!(42))
        );
        assert!(metrics
            .iter()
            .any(|metric| metric.path == "$.pageInfo.totalResults"));
        assert!(metrics
            .iter()
            .any(|metric| metric.path == "$.active" && metric.value == json!(true)));
        assert!(!metrics.iter().any(|metric| metric.path.contains("hidden")));
    }
}

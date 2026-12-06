//! Фоновые HTTP-запросы источников и преобразование JSON в плоский список значений.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::Value as JsonValue;

use super::model::{AuthMode, FetchOutcome, FetchPurpose, FetchedMetric, HttpMethod, SourceConfig};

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
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build();
    let mut request = match config.method {
        HttpMethod::Get => agent.get(&config.url),
        HttpMethod::Post => agent.post(&config.url),
    };
    match config.auth_mode {
        AuthMode::None => {}
        AuthMode::Bearer => {
            if !config.auth_token.is_empty() {
                request = request.set("Authorization", &format!("Bearer {}", config.auth_token));
            }
        }
        AuthMode::Header => {
            if !config.auth_header.trim().is_empty() && !config.auth_token.is_empty() {
                request = request.set(config.auth_header.trim(), &config.auth_token);
            }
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
    match response {
        Ok(response) => {
            let json = response
                .into_json::<JsonValue>()
                .map_err(|error| format!("ответ не является JSON: {error}"))?;
            let mut metrics = Vec::new();
            flatten_json(&json, "$", &mut metrics);
            Ok(metrics)
        }
        Err(ureq::Error::Status(code, _)) => Err(format!("источник вернул HTTP {code}")),
        Err(ureq::Error::Transport(error)) => Err(format!("ошибка соединения: {error}")),
    }
}

/// Раскрывает объекты и массивы, сохраняя JSON-путь каждого скалярного значения.
fn flatten_json(value: &JsonValue, path: &str, output: &mut Vec<FetchedMetric>) {
    const MAX_METRICS: usize = 1_000;
    if output.len() >= MAX_METRICS {
        return;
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
        }),
    }
}

fn metric_name(path: &str) -> String {
    let tail = path.rsplit('.').next().unwrap_or(path);
    tail.replace('_', " ").replace('-', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

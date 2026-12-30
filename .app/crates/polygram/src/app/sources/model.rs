//! Данные внешних источников, их показателей, привязок и истории значений.

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use polygram_core::{MetricKind, MetricValue};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use super::catalog::{needs_key, Service};
use crate::app::id::unique_id;

mod registry;
pub use registry::*;
mod secrets;
pub use secrets::*;
mod values;
pub use values::*;

fn default_auth_query() -> String {
    "key".to_owned()
}

/// Способ HTTP-запроса к универсальному источнику.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
}

/// Способ передачи учётных данных источника.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    #[default]
    None,
    Bearer,
    Header,
    Query,
    OAuth2Refresh,
}

/// Периодичность обновления всех показателей одного источника.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefreshMode {
    #[default]
    Manual,
    Interval,
    Event,
}

/// Назначение фонового обращения к источнику.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchPurpose {
    Test,
    Discover,
    Refresh,
}

/// Скалярное значение, найденное по стабильному пути в JSON-ответе.
#[derive(Clone, Debug, Default)]
pub struct FetchedMetric {
    pub path: String,
    pub name: String,
    pub unit: String,
    pub value: JsonValue,
}

/// Результат фонового обращения к источнику.
#[derive(Clone, Debug)]
pub enum FetchOutcome {
    Success {
        source_id: String,
        purpose: FetchPurpose,
        metrics: Vec<FetchedMetric>,
    },
    Failure {
        source_id: String,
        purpose: FetchPurpose,
        error: String,
    },
}

impl FetchOutcome {
    /// Идентификатор источника, к которому относится ответ.
    pub fn source_id(&self) -> &str {
        match self {
            Self::Success { source_id, .. } | Self::Failure { source_id, .. } => source_id,
        }
    }

    /// Назначение запроса, необходимое для маршрутизации ответа.
    pub fn purpose(&self) -> FetchPurpose {
        match self {
            Self::Success { purpose, .. } | Self::Failure { purpose, .. } => *purpose,
        }
    }
}

/// Привязка внешнего значения к конкретному показателю Процесса.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricBinding {
    pub object: String,
    pub entry: String,
}

/// Обновление привязанного показателя после синхронизации.
#[derive(Clone, Debug)]
pub struct BoundValueUpdate {
    /// Номер источника, который прислал значение.
    pub source: String,
    pub object: String,
    pub entry: String,
    pub value: MetricValue,
}

/// Одно сохранённое наблюдение внешнего значения.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MetricObservation {
    pub observed_at: DateTime<Utc>,
    pub value: MetricValue,
}

/// Внешний показатель с настройками преобразования и привязками к карте.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExternalMetric {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub path: String,
    pub kind: MetricKind,
    pub unit: String,
    pub scale: f64,
    pub value: MetricValue,
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub bindings: Vec<MetricBinding>,
    #[serde(default)]
    pub history: Vec<MetricObservation>,
}

impl ExternalMetric {
    fn from_fetched(fetched: &FetchedMetric, observed_at: DateTime<Utc>) -> Option<Self> {
        // Процент в Polygram — отдельный тип, а не единица числа.
        let percent = fetched.unit == "%";
        let kind = if percent {
            MetricKind::Percentage
        } else {
            infer_kind(&fetched.value)?
        };
        let mut metric = Self {
            id: unique_id("metric"),
            name: fetched.name.clone(),
            icon: "number".to_owned(),
            path: fetched.path.clone(),
            kind,
            unit: if percent {
                String::new()
            } else {
                fetched.unit.clone()
            },
            scale: 1.0,
            value: MetricValue::Null,
            updated_at: None,
            bindings: Vec::new(),
            history: Vec::new(),
        };
        metric.update_value(&fetched.value, observed_at).ok()?;
        Some(metric)
    }

    fn update_value(&mut self, raw: &JsonValue, observed_at: DateTime<Utc>) -> Result<(), String> {
        let value = metric_from_json(self.kind, self.scale, raw)?;
        if self.value != value {
            self.history.push(MetricObservation {
                observed_at,
                value: value.clone(),
            });
            const HISTORY_LIMIT: usize = 1_000;
            if self.history.len() > HISTORY_LIMIT {
                let excess = self.history.len() - HISTORY_LIMIT;
                self.history.drain(0..excess);
            }
        }
        self.value = value;
        self.updated_at = Some(observed_at);
        Ok(())
    }
}

/// Настройки одного универсального источника и все его внешние показатели.
#[derive(Clone, Serialize, Deserialize)]
pub struct SourceConfig {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub url: String,
    pub method: HttpMethod,
    pub body: String,
    pub auth_mode: AuthMode,
    pub auth_header: String,
    #[serde(default = "default_auth_query")]
    pub auth_query: String,
    #[serde(default)]
    pub auth_secret_ref: String,
    #[serde(default, skip_serializing)]
    pub auth_token: String,
    #[serde(default)]
    pub oauth_client_id: String,
    #[serde(default)]
    pub oauth_scope: String,
    pub refresh_mode: RefreshMode,
    pub refresh_interval_secs: u64,
    /// Зарезервировано для поведения после MVP; значения пока могут быть бессрочными.
    pub ttl_seconds: Option<u64>,
    pub enabled: bool,
    pub deleted: bool,
    /// Числа, которые Поли назвала при подключении.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<super::finder::KnownValue>,
    #[serde(default)]
    pub metrics: Vec<ExternalMetric>,
    pub last_sync: Option<DateTime<Utc>>,
    pub last_attempt: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

impl std::fmt::Debug for SourceConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SourceConfig")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("icon", &self.icon)
            .field("url", &redact_url_secrets(&self.url))
            .field("method", &self.method)
            .field("has_body", &!self.body.trim().is_empty())
            .field("auth_mode", &self.auth_mode)
            .field("auth_header", &self.auth_header)
            .field("auth_query", &self.auth_query)
            .field("auth_secret_ref", &self.auth_secret_ref)
            .field("has_auth_token", &!self.auth_token.is_empty())
            .field("oauth_client_id", &self.oauth_client_id)
            .field("oauth_scope", &self.oauth_scope)
            .field("refresh_mode", &self.refresh_mode)
            .field("refresh_interval_secs", &self.refresh_interval_secs)
            .field("ttl_seconds", &self.ttl_seconds)
            .field("enabled", &self.enabled)
            .field("deleted", &self.deleted)
            .field("metrics", &self.metrics)
            .field("last_sync", &self.last_sync)
            .field("last_attempt", &self.last_attempt)
            .field("last_error", &self.last_error)
            .finish()
    }
}

impl SourceConfig {
    /// Создаёт пустую настройку с ручным обновлением и без авторизации.
    pub fn new() -> Self {
        Self {
            id: unique_id("source"),
            name: String::new(),
            icon: "link".to_owned(),
            url: String::new(),
            method: HttpMethod::Get,
            body: String::new(),
            auth_mode: AuthMode::None,
            auth_header: "X-Token".to_owned(),
            auth_query: "key".to_owned(),
            auth_secret_ref: String::new(),
            auth_token: String::new(),
            oauth_client_id: String::new(),
            oauth_scope: "https://www.googleapis.com/auth/analytics.readonly".to_owned(),
            refresh_mode: RefreshMode::Manual,
            refresh_interval_secs: 300,
            ttl_seconds: None,
            enabled: true,
            deleted: false,
            values: Vec::new(),
            metrics: Vec::new(),
            last_sync: None,
            last_attempt: None,
            last_error: None,
        }
    }

    /// Значения давно не обновлялись: на карте они серые.
    pub fn stale(&self, now: DateTime<Utc>) -> bool {
        if self.deleted || self.last_error.as_deref().is_some_and(needs_key) {
            return true;
        }
        // Один пропуск бывает из-за перезапуска, поэтому ждём два срока и не меньше десяти минут.
        let limit = (self.refresh_interval_secs.saturating_mul(2)).max(600);
        self.refresh_mode == RefreshMode::Interval
            && self.last_sync.is_some_and(|time| {
                now.signed_duration_since(time).num_seconds()
                    > i64::try_from(limit).unwrap_or(i64::MAX)
            })
    }

    pub(crate) fn apply_fetch(
        &mut self,
        fetched: &[FetchedMetric],
        allow_new: bool,
        observed_at: DateTime<Utc>,
    ) -> Vec<BoundValueUpdate> {
        let mut updates = Vec::new();
        let mut errors = Vec::new();
        for item in fetched {
            if let Some(index) = self
                .metrics
                .iter()
                .position(|metric| metric.path == item.path)
            {
                let metric = &mut self.metrics[index];
                match metric.update_value(&item.value, observed_at) {
                    Ok(()) => {
                        if self.enabled && !self.deleted {
                            updates.extend(metric.bindings.iter().map(|binding| {
                                BoundValueUpdate {
                                    source: self.id.clone(),
                                    object: binding.object.clone(),
                                    entry: binding.entry.clone(),
                                    value: metric.value.clone(),
                                }
                            }));
                        }
                    }
                    Err(error) => errors.push(format!("{}: {error}", metric.name)),
                }
            } else if allow_new {
                if let Some(metric) = ExternalMetric::from_fetched(item, observed_at) {
                    self.metrics.push(metric);
                }
            }
        }
        self.last_sync = Some(observed_at);
        self.last_error = if errors.is_empty() {
            None
        } else {
            Some(errors.join("; "))
        };
        updates
    }
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn source_urls_hide_embedded_credentials() {
        let url = "https://example.test/events?project=polygram&key=secret-value";
        assert!(url_contains_secret_query(url));
        assert_eq!(
            redact_url_secrets(url),
            "https://example.test/events?project=polygram&key=••••"
        );
        assert!(!url_contains_secret_query(
            "https://example.test/events?project=polygram"
        ));
        assert_eq!(
            redact_url_secrets("https://example.test/events?client_secret=private"),
            "https://example.test/events?client_secret=••••"
        );
    }

    #[test]
    fn source_preserves_custom_metric_and_history_on_refresh() {
        let mut source = SourceConfig::new();
        let fetched = vec![FetchedMetric {
            path: "$.balance".to_owned(),
            name: "balance".to_owned(),
            value: json!(12_345),
            ..Default::default()
        }];
        source.apply_fetch(&fetched, true, Utc::now());
        let metric_id = source.metrics[0].id.clone();
        source.metrics[0].name = "Баланс".to_owned();
        source.metrics[0].kind = MetricKind::Number;
        source.metrics[0].scale = 0.01;
        source.metrics[0].bindings.push(MetricBinding {
            object: "p1".into(),
            entry: "money".into(),
        });

        let updates = source.apply_fetch(&fetched, false, Utc::now());
        assert_eq!(source.metrics.len(), 1);
        assert_eq!(source.metrics[0].name, "Баланс");
        assert_eq!(source.metrics[0].value, MetricValue::Number(123.45));
        assert_eq!(source.metrics[0].history.len(), 2);
        assert_eq!(updates.len(), 1);
        assert_eq!(source.metrics[0].id, metric_id);
        assert_eq!(
            coerce_metric_value(&MetricValue::Text("42".to_owned()), MetricKind::Number),
            MetricValue::Number(42.0)
        );
        assert_eq!(
            metric_from_json(MetricKind::Number, 1.0, &json!("12345"))
                .expect("YouTube-style number"),
            MetricValue::Number(12_345.0)
        );
    }

    #[test]
    fn deleted_source_keeps_values_but_stops_updates() {
        let mut source = SourceConfig::new();
        source.metrics.push(ExternalMetric {
            id: "m".into(),
            name: "m".into(),
            icon: String::new(),
            path: "$.v".into(),
            kind: MetricKind::Number,
            unit: String::new(),
            scale: 1.0,
            value: MetricValue::Number(1.0),
            updated_at: None,
            bindings: vec![MetricBinding {
                object: "p".into(),
                entry: "e".into(),
            }],
            history: Vec::new(),
        });
        source.deleted = true;
        source.enabled = false;
        let updates = source.apply_fetch(
            &[FetchedMetric {
                path: "$.v".into(),
                name: "v".into(),
                value: json!(2),
                ..Default::default()
            }],
            false,
            Utc::now(),
        );
        assert!(updates.is_empty());
        assert_eq!(source.metrics[0].value, MetricValue::Number(2.0));
    }
}

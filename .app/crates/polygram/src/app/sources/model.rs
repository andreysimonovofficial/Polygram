//! Данные внешних источников, их показателей, привязок и истории значений.

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use polygram_core::{MetricKind, MetricValue};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use super::catalog::{needs_key, Service};
use crate::app::id::unique_id;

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
        let kind = if percent { MetricKind::Percentage } else { infer_kind(&fetched.value)? };
        let mut metric = Self {
            id: unique_id("metric"),
            name: fetched.name.clone(),
            icon: "number".to_owned(),
            path: fetched.path.clone(),
            kind,
            unit: if percent { String::new() } else { fetched.unit.clone() },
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
            && self.last_sync.is_some_and(|time| now.signed_duration_since(time).num_seconds() > i64::try_from(limit).unwrap_or(i64::MAX))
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

pub fn url_contains_secret_query(url: &str) -> bool {
    let query = url
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default()
        .split('#')
        .next()
        .unwrap_or_default();
    query.split('&').any(|pair| {
        is_sensitive_query_parameter(pair)
            && pair
                .split_once('=')
                .is_some_and(|(_, value)| !value.is_empty())
    })
}

/// Отделяет ключ, вставленный прямо в ссылку: (ссылка без ключа, имя параметра, ключ).
pub fn split_url_secret(url: &str) -> Option<(String, String, String)> {
    let (base, query) = url.split_once('?')?;
    let query = query.split('#').next()?;
    let secret = query.split('&').find(|pair| is_sensitive_query_parameter(pair))?;
    let (name, key) = secret.split_once('=').filter(|(_, key)| !key.is_empty())?;
    let rest: Vec<_> = query.split('&').filter(|pair| *pair != secret).collect();
    let url = if rest.is_empty() { base.to_owned() } else { format!("{base}?{}", rest.join("&")) };
    Some((url, name.to_owned(), key.to_owned()))
}

fn is_sensitive_query_parameter(pair: &str) -> bool {
    let name = pair
        .split_once('=')
        .map(|(name, _)| name)
        .unwrap_or(pair)
        .replace("%5F", "_")
        .replace("%5f", "_")
        .replace("%2D", "-")
        .replace("%2d", "-")
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "key"
            | "api_key"
            | "api-key"
            | "apikey"
            | "access_key"
            | "access-key"
            | "access_token"
            | "client_secret"
            | "client-secret"
            | "private_key"
            | "private-key"
            | "secret_key"
            | "secret-key"
            | "auth"
            | "auth_token"
            | "auth-token"
            | "token"
            | "secret"
            | "password"
            | "credential"
    )
}

pub fn redact_url_secrets(url: &str) -> String {
    let Some((base, query_and_fragment)) = url.split_once('?') else {
        return url.to_owned();
    };
    let (query, fragment) = query_and_fragment
        .split_once('#')
        .map(|(query, fragment)| (query, Some(fragment)))
        .unwrap_or((query_and_fragment, None));
    let redacted = query
        .split('&')
        .map(|pair| {
            if is_sensitive_query_parameter(pair) {
                format!(
                    "{}=••••",
                    pair.split_once('=').map(|(name, _)| name).unwrap_or(pair)
                )
            } else {
                pair.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("&");
    match fragment {
        Some(fragment) => format!("{base}?{redacted}#{fragment}"),
        None => format!("{base}?{redacted}"),
    }
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// Ключ, который можно взять в несколько подключений.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceKey {
    pub id: String,
    pub name: String,
    pub service: String,
}

/// Реестр источников. Содержит только сохраняемые данные, без сетевых worker-ов.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SourceRegistry {
    sources: Vec<SourceConfig>,
    /// Названия ключей этого компьютера; сами ключи лежат в хранилище Windows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keys: Vec<SourceKey>,
    #[serde(skip)]
    revision: u64,
}

impl SourceRegistry {
    /// Подключения API в порядке их добавления, включая отключённые записи истории.
    pub fn sources(&self) -> &[SourceConfig] {
        &self.sources
    }

    pub fn keys(&self) -> &[SourceKey] {
        &self.keys
    }

    /// Запоминает ключ под понятным названием. Известный ключ названия не меняет.
    pub fn name_key(&mut self, id: &str, service: Service) {
        if self.keys.iter().any(|key| key.id == id) {
            return;
        }
        let same = self.keys.iter().filter(|key| key.service == service.code()).count();
        let name = |number: usize| if number == 0 { format!("Ключ {}", service.name()) } else { format!("Ключ {} {}", service.name(), number + 1) };
        let number = (same..).find(|number| self.keys.iter().all(|key| key.name != name(*number))).unwrap_or(same);
        self.keys.push(SourceKey { id: id.to_owned(), name: name(number), service: service.code().to_owned() });
        self.bump();
    }

    pub fn remove_key(&mut self, id: &str) {
        self.keys.retain(|key| key.id != id);
        self.bump();
    }

    fn references(&self) -> impl Iterator<Item = &String> {
        let used = self.sources.iter().filter(|source| !matches!(source.auth_mode, AuthMode::None | AuthMode::OAuth2Refresh));
        self.keys.iter().map(|key| &key.id).chain(used.map(|source| &source.auth_secret_ref)).filter(|reference| !reference.is_empty())
    }

    pub(crate) fn key_references(&self) -> std::collections::BTreeSet<String> {
        self.references().cloned().collect()
    }

    pub(crate) fn has_key_references(&self) -> bool {
        self.references().next().is_some()
    }

    pub(crate) fn migrate_legacy_secrets(&mut self) {
        for source in &mut self.sources {
            if source.auth_token.trim().is_empty() || !source.auth_secret_ref.is_empty() {
                continue;
            }
            let secret_ref = format!("source:{}", source.id);
            match crate::app::voice::key_store::save_source_secret(&secret_ref, &source.auth_token)
            {
                Ok(()) => {
                    source.auth_secret_ref = secret_ref;
                    source.auth_token.clear();
                }
                Err(error) => {
                    let message = format!(
                        "Не удалось перенести старый секрет подключения в системное хранилище: {error}"
                    );
                    eprintln!("{message}");
                    source.last_error = Some(message);
                }
            }
        }
    }

    /// Монотонный номер изменения для автосохранения.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Найти источник по идентификатору.
    pub fn get(&self, source_id: &str) -> Option<&SourceConfig> {
        self.sources.iter().find(|source| source.id == source_id)
    }

    /// Добавить новый источник.
    pub fn add_source(&mut self, source: SourceConfig) {
        self.sources.push(source);
        self.bump();
    }

    /// Заменить настройки существующего источника, сохранив его идентификатор.
    pub fn update_source(&mut self, source: SourceConfig) {
        if let Some(existing) = self.sources.iter_mut().find(|item| item.id == source.id) {
            *existing = source;
            self.bump();
        }
    }

    /// Отметить начало запроса, чтобы периодический планировщик не дублировал работу.
    pub fn mark_attempt(&mut self, source_id: &str) {
        if let Some(source) = self.sources.iter_mut().find(|item| item.id == source_id) {
            source.last_attempt = Some(Utc::now());
            source.last_error = None;
            self.bump();
        }
    }

    /// Применить ответ worker-а и вернуть значения для привязанных показателей карты.
    pub fn apply_outcome(&mut self, outcome: FetchOutcome) -> Vec<BoundValueUpdate> {
        let updates = match outcome {
            FetchOutcome::Success {
                source_id,
                purpose,
                metrics,
            } => {
                let allow_new = purpose != FetchPurpose::Refresh;
                self.sources
                    .iter_mut()
                    .find(|source| source.id == source_id)
                    .map(|source| source.apply_fetch(&metrics, allow_new, Utc::now()))
                    .unwrap_or_default()
            }
            FetchOutcome::Failure {
                source_id, error, ..
            } => {
                if let Some(source) = self.sources.iter_mut().find(|item| item.id == source_id) {
                    source.last_error = Some(error);
                }
                Vec::new()
            }
        };
        self.bump();
        updates
    }

    /// Мягкое удаление: связи отключаются, а значения и история остаются.
    pub fn set_deleted(&mut self, source_id: &str, deleted: bool) {
        if let Some(source) = self.sources.iter_mut().find(|item| item.id == source_id) {
            source.deleted = deleted;
            source.enabled = !deleted;
            self.bump();
        }
    }

    /// Удалить подключение из реестра вместе с его значениями и историей.
    pub fn remove_source(&mut self, source_id: &str) -> bool {
        let Some(source_ix) = self
            .sources
            .iter()
            .position(|source| source.id == source_id)
        else {
            return false;
        };
        self.sources.remove(source_ix);
        self.bump();
        true
    }

    /// Добавить привязку внешнего показателя к показателю Polygram.
    pub fn add_binding(&mut self, source_id: &str, metric_id: &str, binding: MetricBinding) {
        if let Some(metric) = self
            .sources
            .iter_mut()
            .find(|source| source.id == source_id)
            .and_then(|source| {
                source
                    .metrics
                    .iter_mut()
                    .find(|metric| metric.id == metric_id)
            })
        {
            if !metric.bindings.contains(&binding) {
                metric.bindings.push(binding);
                self.bump();
            }
        }
    }

    /// Убрать одну привязку, не удаляя внешнее значение и его историю.
    pub fn remove_binding(&mut self, source_id: &str, metric_id: &str, binding: &MetricBinding) {
        if let Some(metric) = self
            .sources
            .iter_mut()
            .find(|source| source.id == source_id)
            .and_then(|source| {
                source
                    .metrics
                    .iter_mut()
                    .find(|metric| metric.id == metric_id)
            })
        {
            metric.bindings.retain(|item| item != binding);
            self.bump();
        }
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

fn infer_kind(value: &JsonValue) -> Option<MetricKind> {
    match value {
        JsonValue::Number(_) => Some(MetricKind::Number),
        JsonValue::Bool(_) => Some(MetricKind::Binary),
        JsonValue::String(_) => Some(MetricKind::Text),
        _ => None,
    }
}

fn parse_number(value: &JsonValue) -> Result<f64, String> {
    match value {
        JsonValue::Number(number) => number
            .as_f64()
            .ok_or_else(|| "число вне диапазона".to_owned()),
        JsonValue::Bool(value) => Ok(if *value { 1.0 } else { 0.0 }),
        JsonValue::String(text) => text
            .trim()
            .replace(' ', "")
            .replace(',', ".")
            .parse::<f64>()
            .map_err(|_| format!("«{text}» не является числом")),
        _ => Err("ожидалось скалярное число".to_owned()),
    }
}

fn parse_date(value: &JsonValue) -> Result<DateTime<Utc>, String> {
    let text = value
        .as_str()
        .ok_or_else(|| "ожидалась строка даты".to_owned())?
        .trim();
    if let Ok(date) = DateTime::parse_from_rfc3339(text) {
        return Ok(polygram_core::types::local_clock(date));
    }
    for format in ["%d.%m.%Y %H:%M", "%d.%m.%Y"] {
        if let Ok(date) = chrono::NaiveDateTime::parse_from_str(text, format) {
            return Ok(Utc.from_utc_datetime(&date));
        }
        if let Ok(date) = NaiveDate::parse_from_str(text, format) {
            let date_time = date.and_hms_opt(0, 0, 0).expect("полночь существует");
            return Ok(Utc.from_utc_datetime(&date_time));
        }
    }
    Err(format!("неизвестный формат даты «{text}»"))
}

/// Преобразует JSON-скаляр по настройкам внешнего показателя.
pub fn metric_from_json(
    kind: MetricKind,
    scale: f64,
    value: &JsonValue,
) -> Result<MetricValue, String> {
    let scale = if scale.is_finite() { scale } else { 1.0 };
    match kind {
        MetricKind::Number => {
            parse_number(value).map(|number| MetricValue::Number(number * scale))
        }
        MetricKind::Percentage => {
            parse_number(value).map(|number| MetricValue::Percentage(number * scale))
        }
        MetricKind::Duration => {
            parse_number(value).map(|number| MetricValue::Duration((number * scale).round() as i64))
        }
        MetricKind::Binary => match value {
            JsonValue::Bool(value) => Ok(MetricValue::Binary(*value)),
            JsonValue::Number(_) => {
                parse_number(value).map(|number| MetricValue::Binary(number != 0.0))
            }
            JsonValue::String(text) => match text.trim().to_lowercase().as_str() {
                "true" | "yes" | "да" | "1" => Ok(MetricValue::Binary(true)),
                "false" | "no" | "нет" | "0" => Ok(MetricValue::Binary(false)),
                _ => Err(format!("«{text}» не является булевым значением")),
            },
            _ => Err("ожидалось булево значение".to_owned()),
        },
        MetricKind::Date => parse_date(value).map(MetricValue::Date),
        MetricKind::Deadline => parse_date(value).map(MetricValue::Deadline),
        MetricKind::Text => Ok(MetricValue::Text(match value {
            JsonValue::String(text) => text.clone(),
            _ => value.to_string(),
        })),
        _ => Err("этот тип пока не поддерживается источником".to_owned()),
    }
}

fn coercible_number(value: &MetricValue) -> Option<f64> {
    value.as_f64().or_else(|| match value {
        MetricValue::Text(text) => text
            .trim()
            .replace(' ', "")
            .replace(',', ".")
            .parse::<f64>()
            .ok(),
        _ => None,
    })
}

/// Приводит внешнее значение к типу показателя Polygram без потери числового смысла.
pub fn coerce_metric_value(value: &MetricValue, target: MetricKind) -> MetricValue {
    match target {
        MetricKind::Number => {
            coercible_number(value)
                .map(MetricValue::Number)
                .unwrap_or_else(|| value.clone())
        }
        MetricKind::Percentage => coercible_number(value)
            .map(MetricValue::Percentage)
            .unwrap_or_else(|| value.clone()),
        MetricKind::Duration => coercible_number(value)
            .map(|number| MetricValue::Duration(number.round() as i64))
            .unwrap_or_else(|| value.clone()),
        MetricKind::Binary => match value {
            MetricValue::Binary(_) => value.clone(),
            _ => coercible_number(value)
                .map(|number| MetricValue::Binary(number != 0.0))
                .unwrap_or(MetricValue::Null),
        },
        MetricKind::Text => MetricValue::Text(value.to_string()),
        _ => value.clone(),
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

//! Базовые типы ядра: индексы, виды показателей, статусы, направления контейнеров.
//!
//! Показатель (MetricDef) — глобальная сущность на весь холст.
//! Запись контейнера (ObjectMetric) — локальная в объекте, ссылается на MetricDef,
//! хранит своё значение, необходимое и максимум для этого объекта.

use chrono::{DateTime, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};

/// Допуск сравнения чисел.
pub const EPS: f64 = 1e-4;

/// Лимит показателей, которое можно добавить через интерфейс на одну сторону объекта.
pub const MAX_UI_METRICS_PER_SIDE: usize = 4;

/// Служебное значение «нет» для связных списков.
pub(crate) const NONE: u32 = u32::MAX;

macro_rules! ix_type {
    ($name:ident) => {
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        pub struct $name(pub u32);
        impl $name {
            #[inline]
            pub fn idx(self) -> usize {
                self.0 as usize
            }
        }
    };
}

ix_type!(ObjectIx);
ix_type!(MetricDefIx);
ix_type!(EntryIx);
ix_type!(EdgeIx);

/// Логический тип показателя. Определяет семантику значения и способ расчёта статуса.
///
/// Деньги, часы и штуки — это число со своей единицей измерения. Прежние отдельные типы
/// («Деньги», «Время», «Формула», «Отметка времени») читаются из старых карт как число.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MetricKind {
    #[default]
    #[serde(
        alias = "money",
        alias = "time",
        alias = "formula",
        alias = "timestamp"
    )]
    Number,
    Date,
    Deadline,
    /// Регулярный запуск: удовлетворён, когда наступило время.
    Repeat,
    Percentage,
    Binary,
    Duration,
    Text,
}

/// Типизированное значение показателя.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
#[non_exhaustive]
pub enum MetricValue {
    Null,
    #[serde(alias = "Money")]
    Number(f64),
    /// Дата и срок хранят местное время как есть: «18:30» остаётся «18:30» на любом компьютере.
    Date(DateTime<Utc>),
    Deadline(DateTime<Utc>),
    Repeat(crate::repeat::Repeat),
    Duration(i64),
    Percentage(f64),
    Binary(bool),
    Text(String),
}

impl Default for MetricValue {
    fn default() -> Self {
        MetricValue::Null
    }
}

impl MetricValue {
    /// Извлечь f64 для числовых операций.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            MetricValue::Number(v) => Some(*v),
            MetricValue::Percentage(v) => Some(*v),
            MetricValue::Duration(v) => Some(*v as f64),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, MetricValue::Null)
    }

    /// То же значение в другом типе. `Null` — в новом типе оно ничего не значит.
    pub fn converted(&self, kind: MetricKind) -> MetricValue {
        let number = || match self {
            MetricValue::Number(value) | MetricValue::Percentage(value) => Some(*value),
            MetricValue::Duration(milliseconds) => Some(*milliseconds as f64 / 3_600_000.0),
            MetricValue::Text(text) => leading_number(text),
            _ => None,
        };
        match (kind, self) {
            (_, MetricValue::Null) => MetricValue::Null,
            (MetricKind::Number, _) => number().map_or(MetricValue::Null, MetricValue::Number),
            (MetricKind::Percentage, _) => {
                number().map_or(MetricValue::Null, MetricValue::Percentage)
            }
            (MetricKind::Duration, _) => number().map_or(MetricValue::Null, |hours| {
                MetricValue::Duration((hours * 3_600_000.0).round() as i64)
            }),
            (MetricKind::Text, value) => MetricValue::Text(value.to_string()),
            (MetricKind::Binary, MetricValue::Binary(flag)) => MetricValue::Binary(*flag),
            (MetricKind::Date, MetricValue::Date(at) | MetricValue::Deadline(at)) => {
                MetricValue::Date(*at)
            }
            (MetricKind::Deadline, MetricValue::Date(at) | MetricValue::Deadline(at)) => {
                MetricValue::Deadline(*at)
            }
            (MetricKind::Repeat, MetricValue::Repeat(repeat)) => {
                MetricValue::Repeat(repeat.clone())
            }
            _ => MetricValue::Null,
        }
    }
}

impl std::fmt::Display for MetricValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MetricValue::Null => write!(f, "–"),
            MetricValue::Number(v) => write!(f, "{}", written(*v)),
            MetricValue::Date(dt) if dt.time() == chrono::NaiveTime::MIN => {
                write!(f, "{}", dt.format("%d.%m.%Y"))
            }
            MetricValue::Date(dt) => write!(f, "{}", dt.format("%d.%m.%Y %H:%M")),
            MetricValue::Deadline(dt) => write!(f, "{}", dt.format("%d.%m.%Y %H:%M")),
            MetricValue::Repeat(repeat) => write!(f, "{repeat}"),
            MetricValue::Duration(ms) => {
                let secs = *ms / 1000;
                let h = secs / 3600;
                let m = (secs % 3600) / 60;
                write!(f, "{h}:{m:02}")
            }
            MetricValue::Percentage(v) => write!(f, "{}%", written(*v)),
            MetricValue::Binary(b) => write!(f, "{}", if *b { "да" } else { "нет" }),
            MetricValue::Text(s) => write!(f, "{s}"),
        }
    }
}

/// Число в начале текста: «5», «1 240,5 ₴», «5 шт.».
pub fn leading_number(text: &str) -> Option<f64> {
    let mut plain = String::new();
    let mut signs = text.trim().chars().peekable();
    while let Some(sign) = signs.next() {
        match sign {
            '0'..='9' => plain.push(sign),
            '-' | '−' if plain.is_empty() => plain.push('-'),
            '.' | ',' if !plain.contains('.') && signs.peek().is_some_and(char::is_ascii_digit) => {
                plain.push('.')
            }
            sign if sign.is_whitespace() && signs.peek().is_some_and(char::is_ascii_digit) => {}
            // «5-6 шт» и «12.10.2026» — не одно число.
            '.' | ',' | '-' | '−' | '/' | ':' if signs.peek().is_some_and(char::is_ascii_digit) => {
                return None
            }
            _ => break,
        }
    }
    plain.parse().ok().filter(|value: &f64| value.is_finite())
}

/// Число, как его пишут люди: с запятой, без хвоста двоичной дроби и без «-0».
fn written(value: f64) -> String {
    let rounded = (value * 1e6).round() / 1e6;
    let value = if rounded.is_finite() { rounded } else { value };
    // Сумма пустого списка в Rust — минус ноль.
    (value + 0.0).to_string().replace('.', ",")
}

/// Момент по местным часам в том виде, в каком его хранят дата и срок.
pub fn local_clock<Tz: TimeZone>(moment: DateTime<Tz>) -> DateTime<Utc> {
    moment.with_timezone(&Local).naive_local().and_utc()
}

/// Направление контейнера: Запрос (вход) или Результат.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Request,
    Result,
}

/// Вид узла иерархии: Отдел → Процесс → Контейнер → Показатель.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum NodeKind {
    #[default]
    Process,
    Department,
    Container,
    Metric,
}

impl NodeKind {
    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Process => "Процесс",
            Self::Department => "Отдел",
            Self::Container => "Контейнер",
            Self::Metric => "Показатель",
        }
    }

    /// Может ли узел иметь дочерние объекты (кроме листового Показателя).
    pub fn can_have_children(self) -> bool {
        matches!(self, Self::Department | Self::Process | Self::Container)
    }
}

/// Направление контейнера: Запрос (вход) или Результат (выход).
/// Дублирует Direction для ясности в контексте ObjectData.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ContainerDirection {
    #[default]
    Request,
    Result,
}

impl ContainerDirection {
    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Request => "Запрос",
            Self::Result => "Результат",
        }
    }

    pub fn into_direction(self) -> Direction {
        match self {
            Self::Request => Direction::Request,
            Self::Result => Direction::Result,
        }
    }
}

/// Область видимости команды.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Scope {
    #[default]
    Root,
}

/// Глобальный показатель: единый для всего холста.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricDef {
    pub id: String,
    pub name: String,
    pub kind: MetricKind,
    pub unit: String,
    pub api: Option<MetricApi>,
}

/// Запись контейнера объекта: ссылка на глобальный показатель с локальными значениями.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectMetric {
    pub id: String,
    pub metric_def: MetricDefIx,
    pub direction: Direction,
    pub value: MetricValue,
    pub required: MetricValue,
    pub max: Option<MetricValue>,
    pub fact: MetricValue,
    pub alive: bool,
}

/// Единая «правда» о состоянии показателя.
/// Приоритет показа: Ожидается > В процессе > В избытке > Обеспечен / Удовлетворён.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusCode {
    Ok,
    Surplus,
    InProgress,
    Expected,
}

impl StatusCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Surplus => "surplus",
            Self::InProgress => "in_progress",
            Self::Expected => "expected",
        }
    }

    pub fn label_ru(self, dir: Direction) -> &'static str {
        match self {
            Self::Ok => match dir {
                Direction::Request => "УДОВЛЕТВОРЁН",
                Direction::Result => "ОБЕСПЕЧЕН",
            },
            Self::Surplus => "В ИЗБЫТКЕ",
            Self::InProgress => "В ПРОЦЕССЕ",
            Self::Expected => "ОЖИДАЕТСЯ",
        }
    }

    pub fn priority(self) -> u8 {
        match self {
            Self::Ok => 0,
            Self::Surplus => 1,
            Self::InProgress => 2,
            Self::Expected => 3,
        }
    }
}

/// Подсказка парсинга значения из источника.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ParseHint {
    #[default]
    None,
    DateFormat(String),
    DurationUnit(String),
    NumberFormat(String),
}

/// Привязка показателя к внешнему источнику API.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricApi {
    pub connector: String,
    pub cell: String,
    #[serde(default)]
    pub parse_hint: ParseHint,
}

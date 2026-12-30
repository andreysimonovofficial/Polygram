//! Числа, даты и тексты из ответа сервиса.

use super::*;

pub(super) fn infer_kind(value: &JsonValue) -> Option<MetricKind> {
    match value {
        JsonValue::Number(_) => Some(MetricKind::Number),
        JsonValue::Bool(_) => Some(MetricKind::Binary),
        JsonValue::String(_) => Some(MetricKind::Text),
        _ => None,
    }
}

pub(super) fn parse_number(value: &JsonValue) -> Result<f64, String> {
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

pub(super) fn parse_date(value: &JsonValue) -> Result<DateTime<Utc>, String> {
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

pub(super) fn coercible_number(value: &MetricValue) -> Option<f64> {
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

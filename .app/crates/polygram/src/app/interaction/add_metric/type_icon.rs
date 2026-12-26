//! Иконка типа показателя, логика циклического перебора типов и парсинг значений.

use chrono::{NaiveDate, NaiveDateTime};
use egui_lucide::Lucide;
use polygram_core::{types::local_clock, MetricKind, MetricValue, Repeat};

/// Иконка Lucide для данного типа показателя.
pub fn metric_kind_icon(kind: MetricKind) -> Lucide {
    match kind {
        MetricKind::Number => Lucide::Hash,
        MetricKind::Date => Lucide::Calendar,
        MetricKind::Deadline => Lucide::CalendarClock,
        MetricKind::Repeat => Lucide::Repeat,
        MetricKind::Percentage => Lucide::Percent,
        MetricKind::Binary => Lucide::ToggleRight,
        MetricKind::Duration => Lucide::Clock,
        MetricKind::Text => Lucide::FileText,
        _ => Lucide::Hash,
    }
}

/// Следующий тип показателя при клике на иконку типа.
pub fn metric_kind_next(kind: MetricKind) -> MetricKind {
    match kind {
        MetricKind::Number => MetricKind::Date,
        MetricKind::Date => MetricKind::Deadline,
        MetricKind::Deadline => MetricKind::Repeat,
        MetricKind::Repeat => MetricKind::Percentage,
        MetricKind::Percentage => MetricKind::Binary,
        MetricKind::Binary => MetricKind::Duration,
        MetricKind::Duration => MetricKind::Text,
        MetricKind::Text => MetricKind::Number,
        _ => MetricKind::Number,
    }
}

/// Является ли тип показателя датовым (Date / Deadline).
pub fn is_date_kind(kind: MetricKind) -> bool {
    matches!(kind, MetricKind::Date | MetricKind::Deadline)
}

/// Преобразовать строку из текстового поля в MetricValue согласно типу показателя.
pub fn parse_metric_value(s: &str, kind: MetricKind) -> MetricValue {
    let trimmed = s.trim();
    match kind {
        MetricKind::Number => number(trimmed).map_or(MetricValue::Null, MetricValue::Number),
        MetricKind::Percentage => {
            number(trimmed.trim_end_matches('%')).map_or(MetricValue::Null, MetricValue::Percentage)
        }
        MetricKind::Duration => duration(trimmed).map_or(MetricValue::Null, MetricValue::Duration),
        MetricKind::Date | MetricKind::Deadline => {
            if let Ok(dt) = NaiveDateTime::parse_from_str(trimmed, "%d.%m.%Y %H:%M")
                .map(|date_time| date_time.and_utc())
                .or_else(|_| {
                    NaiveDate::parse_from_str(trimmed, "%d.%m.%Y")
                        .map(|date| date.and_hms_opt(0, 0, 0).unwrap().and_utc())
                })
                .or_else(|_| {
                    chrono::DateTime::parse_from_rfc3339(trimmed).map(local_clock)
                })
            {
                match kind {
                    MetricKind::Deadline => MetricValue::Deadline(dt),
                    _ => MetricValue::Date(dt),
                }
            } else {
                MetricValue::Null
            }
        }
        MetricKind::Binary => match trimmed.to_lowercase().as_str() {
            "true" | "1" | "да" | "yes" => MetricValue::Binary(true),
            "false" | "0" | "нет" | "no" => MetricValue::Binary(false),
            _ => MetricValue::Null,
        },
        MetricKind::Repeat => {
            Repeat::parse(trimmed, local_clock(chrono::Utc::now())).map_or(MetricValue::Null, MetricValue::Repeat)
        }
        MetricKind::Text => MetricValue::Text(trimmed.to_owned()),
        _ => MetricValue::Null,
    }
}

/// Число, как его пишут люди: «19,99» и «1 240».
fn number(text: &str) -> Option<f64> {
    let plain: String = text.chars().filter(|sign| !sign.is_whitespace()).collect();
    plain.replace(',', ".").parse().ok().filter(|value: &f64| value.is_finite())
}

/// Длительность в миллисекундах: «2:05», «1 ч 30 мин», «45 мин»; число без единицы — минуты.
fn duration(text: &str) -> Option<i64> {
    const MINUTE: f64 = 60_000.0;
    if let Some((hours, minutes)) = text.split_once(':') {
        let hours: u32 = hours.trim().parse().ok()?;
        let minutes: u32 = minutes.trim().parse().ok().filter(|minutes| *minutes < 60)?;
        return Some((i64::from(hours) * 60 + i64::from(minutes)) * MINUTE as i64);
    }
    let text = text.to_lowercase();
    let (hours, rest) = match text.split_once('ч') {
        Some((hours, rest)) => (number(hours)?, rest),
        None => (0.0, text.as_str()),
    };
    let rest = rest.trim().trim_end_matches('.').trim_end_matches("мин").trim_end_matches('м');
    let minutes = if rest.trim().is_empty() && hours > 0.0 { 0.0 } else { number(rest)? };
    let total = (hours * 60.0 + minutes) * MINUTE;
    (total >= 0.0).then(|| total.round() as i64)
}

#[cfg(test)]
mod tests {
    use chrono::{Datelike, Timelike};

    use super::parse_metric_value;
    use polygram_core::{MetricKind, MetricValue};

    #[test]
    fn parses_formatted_percentage_duration_and_deadline_without_value_loss() {
        assert_eq!(
            parse_metric_value("42.5%", MetricKind::Percentage),
            MetricValue::Percentage(42.5)
        );
        assert_eq!(
            parse_metric_value("2:05", MetricKind::Duration),
            MetricValue::Duration(7_500_000)
        );
        let deadline = parse_metric_value("10.12.2026 18:30", MetricKind::Deadline);
        let MetricValue::Deadline(date_time) = deadline else {
            panic!("Ожидался срок с датой и временем");
        };
        assert_eq!(date_time.day(), 10);
        assert_eq!(date_time.month(), 12);
        assert_eq!(date_time.year(), 2026);
        assert_eq!(date_time.hour(), 18);
        assert_eq!(date_time.minute(), 30);
    }

    #[test]
    fn numbers_and_durations_are_read_as_people_write_them() {
        let read = |text, kind| parse_metric_value(text, kind);
        assert_eq!(read("19,99", MetricKind::Number), MetricValue::Number(19.99));
        assert_eq!(read("1 240,5", MetricKind::Number), MetricValue::Number(1240.5));
        assert_eq!(read("много", MetricKind::Number), MetricValue::Null);
        for (text, minutes) in [("5", 5), ("45 мин", 45), ("2 ч", 120), ("1 ч 30 мин", 90), ("1,5 ч", 90), ("0", 0)] {
            assert_eq!(read(text, MetricKind::Duration), MetricValue::Duration(minutes * 60_000), "{text}");
        }
        for text in ["", "2:75", "-5", "скоро"] {
            assert_eq!(read(text, MetricKind::Duration), MetricValue::Null, "{text}");
        }
    }
}

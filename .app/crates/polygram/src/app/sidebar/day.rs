//! Дата словами, как её пишут в заметках и списках.

use chrono::{Datelike, NaiveDate};

pub(crate) const MONTHS: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];

/// «Сегодня, 28 декабря», «Вчера, 27 декабря», «3 марта», «3 марта 2025».
pub(crate) fn day_line(date: NaiveDate, today: NaiveDate) -> String {
    let day = format!("{} {}", date.day(), MONTHS[date.month0() as usize]);
    match (today - date).num_days() {
        0 => format!("Сегодня, {day}"),
        1 => format!("Вчера, {day}"),
        -1 => format!("Завтра, {day}"),
        _ if date.year() == today.year() => day,
        _ => format!("{day} {}", date.year()),
    }
}

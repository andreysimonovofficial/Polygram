//! Выбор даты и времени: словами («завтра в 9»), кнопками или по календарю.

use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use egui::{vec2, Ui};

use super::kit::{note, row};
use crate::app::sidebar::{day::MONTHS, style};
use crate::app::{calendar, controls};

const DAY_STEMS: [&str; 7] = [
    "понедельник",
    "вторник",
    "сред",
    "четверг",
    "пятниц",
    "суббот",
    "воскресен",
];

/// Выбранный момент и то, что человек сейчас печатает.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    pub date: Option<NaiveDate>,
    /// Пусто — весь день.
    pub time: Option<NaiveTime>,
    month: Option<NaiveDate>,
    words: String,
    clock: String,
}

impl Moment {
    pub fn new(date: Option<NaiveDate>, time: Option<NaiveTime>) -> Self {
        Self {
            date,
            time,
            clock: time.map(show_time).unwrap_or_default(),
            ..Self::default()
        }
    }

    pub fn value(&self) -> Option<NaiveDateTime> {
        Some(self.date?.and_time(self.time.unwrap_or_default()))
    }

    fn set_date(&mut self, date: NaiveDate) {
        self.date = Some(date);
        self.month = None;
        self.words.clear();
    }

    fn set_time(&mut self, time: Option<NaiveTime>) {
        self.time = time;
        self.clock = time.map(show_time).unwrap_or_default();
    }

    /// `whole_day` — можно оставить дату без времени.
    pub fn ui(&mut self, ui: &mut Ui, whole_day: bool) {
        let now = chrono::Local::now().naive_local();
        let today = now.date();
        if !whole_day && self.time.is_none() {
            self.set_time(NaiveTime::from_hms_opt(9, 0, 0));
        }
        if ui
            .add(
                controls::field(&mut self.words)
                    .font(style::semibold(26.0))
                    .hint_text("завтра в 9"),
            )
            .changed()
        {
            if let Some((date, time)) = read_words(&self.words, now) {
                self.date = Some(date);
                self.month = None;
                if time.is_some() {
                    self.set_time(time);
                }
            }
        }
        if self.words.trim().is_empty() || read_words(&self.words, now).is_some() {
            note(ui, "Напишите словами или выберите ниже");
        } else {
            note(
                ui,
                "Так пока не понимаю. Например: завтра в 9, в пятницу, 15 января",
            );
        }
        let monday = u64::from(7 - today.weekday().num_days_from_monday());
        row(ui, |ui| {
            for (text, days) in [
                ("Сегодня", 0),
                ("Завтра", 1),
                ("В понедельник", monday),
                ("Через неделю", 7),
            ] {
                let date = today + Days::new(days);
                if controls::tab(ui, text, self.date == Some(date)) {
                    self.set_date(date);
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            ui.vertical(|ui| self.calendar(ui, today));
            ui.vertical(|ui| {
                if self.time.is_none() {
                    if controls::tab(ui, "Добавить время", false) {
                        self.set_time(NaiveTime::from_hms_opt(9, 0, 0));
                    }
                    return;
                }
                clock(ui, &mut self.time, &mut self.clock);
                if whole_day && controls::tab(ui, "Без времени", false) {
                    self.set_time(None);
                }
            });
        });
        if let Some(date) = self.date {
            let time = self
                .time
                .map(|time| format!(", {}", show_time(time)))
                .unwrap_or_default();
            ui.label(
                egui::RichText::new(show_date(date, today) + &time).font(style::semibold(14.0)),
            );
        }
    }

    fn calendar(&mut self, ui: &mut Ui, today: NaiveDate) {
        if let Some(date) = calendar::month(
            ui,
            &mut self.month,
            self.date.map(|date| (date, date)),
            today,
        ) {
            self.set_date(date);
        }
    }
}

/// Время: поле «9:30» и частые часы кнопками. Недописанное время ничего не меняет.
pub fn clock(ui: &mut Ui, time: &mut Option<NaiveTime>, text: &mut String) {
    const CELL: egui::Vec2 = vec2(50.0, controls::HEIGHT);
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
    ui.set_max_width(CELL.x * 3.0 + 8.0);
    let input = ui.add(
        controls::field(text)
            .font(style::mono_medium(14.0))
            .hint_text("9:30"),
    );
    if input.changed() {
        if let Some(read) = read_time(text) {
            *time = Some(read);
        }
    } else if !input.has_focus() {
        *text = time.map(show_time).unwrap_or_default();
    }
    let (hour, minute) = time.map_or((9, 0), |time| (time.hour(), time.minute()));
    let mut picked = None;
    for hours in [[8, 9, 10], [11, 12, 13], [14, 15, 16], [17, 18, 20]] {
        ui.horizontal(|ui| {
            for value in hours {
                if controls::day(
                    ui,
                    &format!("{value:02}"),
                    time.is_some() && hour == value,
                    CELL,
                )
                .clicked()
                {
                    picked = NaiveTime::from_hms_opt(value, minute, 0);
                }
            }
        });
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        for value in [0, 15, 30] {
            if controls::day(
                ui,
                &format!(":{value:02}"),
                time.is_some() && minute == value,
                CELL,
            )
            .clicked()
            {
                picked = NaiveTime::from_hms_opt(hour, value, 0);
            }
        }
    });
    if picked.is_some() {
        *time = picked;
        *text = time.map(show_time).unwrap_or_default();
    }
}

pub fn show_time(time: NaiveTime) -> String {
    time.format("%H:%M").to_string()
}

/// «завтра, 27 декабря»; год виден, если он другой.
pub fn show_date(date: NaiveDate, today: NaiveDate) -> String {
    let near = match (date - today).num_days() {
        -1 => "вчера, ",
        0 => "сегодня, ",
        1 => "завтра, ",
        _ => "",
    };
    let year = if date.year() == today.year() {
        String::new()
    } else {
        format!(" {}", date.year())
    };
    format!(
        "{near}{} {}{year}",
        date.day(),
        MONTHS[date.month0() as usize]
    )
}

fn read_time(text: &str) -> Option<NaiveTime> {
    let (hour, minute) = text
        .trim()
        .split_once([':', '.'])
        .unwrap_or((text.trim(), "0"));
    let two = |text: &str| {
        (1..=2).contains(&text.len()) && text.bytes().all(|sign| sign.is_ascii_digit())
    };
    (two(hour) && two(minute))
        .then(|| NaiveTime::from_hms_opt(hour.parse().ok()?, minute.parse().ok()?, 0))?
}

/// Дата и время обычными словами. `None` — фраза непонятна.
pub fn read_words(text: &str, now: NaiveDateTime) -> Option<(NaiveDate, Option<NaiveTime>)> {
    let today = now.date();
    let text = text.to_lowercase().replace(',', " ");
    let mut words = text.split_whitespace().peekable();
    let (mut date, mut time) = (None, None);
    while let Some(word) = words.next() {
        let number: Option<u32> = word.trim_end_matches("-го").parse().ok();
        match word {
            "в" | "во" | "к" | "до" | "года" => {}
            "сегодня" => date = Some(today),
            "завтра" => date = Some(today + Days::new(1)),
            "послезавтра" => date = Some(today + Days::new(2)),
            "утра" => {}
            "дня" | "вечера" => {
                let hour = time.map(|time: NaiveTime| time.hour())?;
                if hour < 12 {
                    time = time?.with_hour(hour + 12);
                }
            }
            "через" => {
                let count = words.peek().and_then(|word| word.parse::<u32>().ok());
                if count.is_some() {
                    words.next();
                }
                let count = count.unwrap_or(1).min(100_000);
                let unit = words.next()?;
                if unit.starts_with("ч") || unit.starts_with("мин") {
                    let minutes = if unit.starts_with('ч') {
                        i64::from(count) * 60
                    } else {
                        i64::from(count)
                    };
                    let moment = now.checked_add_signed(chrono::Duration::minutes(minutes))?;
                    (date, time) = (
                        Some(moment.date()),
                        moment.time().with_second(0)?.with_nanosecond(0),
                    );
                } else if unit.starts_with("недел") {
                    date = today.checked_add_days(Days::new(u64::from(count) * 7));
                } else if unit.starts_with("месяц") {
                    date = today.checked_add_months(Months::new(count));
                } else if unit.starts_with("д") {
                    date = today.checked_add_days(Days::new(u64::from(count)));
                } else {
                    return None;
                }
            }
            _ if number.is_some() => {
                let number = number?;
                let month = words
                    .peek()
                    .and_then(|word| MONTHS.iter().position(|month| month == word));
                if let Some(month) = month {
                    words.next();
                    let year = words
                        .peek()
                        .and_then(|word| word.parse::<i32>().ok())
                        .filter(|year| (2000..3000).contains(year));
                    if year.is_some() {
                        words.next();
                    }
                    date = Some(nearest(number, month as u32 + 1, year, today)?);
                } else {
                    time = Some(read_time(word)?);
                }
            }
            _ => {
                if let Some(day) = DAY_STEMS.iter().position(|stem| word.starts_with(stem)) {
                    let shift =
                        (day as u64 + 7 - u64::from(today.weekday().num_days_from_monday())) % 7;
                    date = Some(today + Days::new(if shift == 0 { 7 } else { shift }));
                } else if let Some((day, month, year)) = numbers(word).filter(|_| date.is_none()) {
                    date = Some(nearest(day, month, year, today)?);
                } else {
                    time = Some(read_time(word)?);
                }
            }
        }
    }
    let date = date.or_else(|| {
        // Одно время — ближайшее: сегодня или уже завтра.
        time.map(|time| {
            if time > now.time() {
                today
            } else {
                today + Days::new(1)
            }
        })
    })?;
    Some((date, time))
}

/// «27.12» и «27.12.2026».
fn numbers(word: &str) -> Option<(u32, u32, Option<i32>)> {
    let mut parts = word.split('.');
    let (day, month) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let year = match parts.next().filter(|year| !year.is_empty()) {
        Some(year) => {
            Some(
                year.parse::<i32>()
                    .ok()
                    .map(|year| if year < 100 { year + 2000 } else { year })?,
            )
        }
        None => None,
    };
    ((1..=31).contains(&day) && (1..=12).contains(&month) && parts.next().is_none())
        .then_some((day, month, year))
}

/// Дата без года — ближайшая впереди.
fn nearest(day: u32, month: u32, year: Option<i32>, today: NaiveDate) -> Option<NaiveDate> {
    if year.is_some() {
        return NaiveDate::from_ymd_opt(year?, month, day);
    }
    (today.year()..today.year() + 5)
        .filter_map(|year| NaiveDate::from_ymd_opt(year, month, day))
        .find(|date| *date >= today)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_from_ordinary_words() {
        // 26.12.2026 — суббота.
        let now = NaiveDateTime::parse_from_str("26.12.2026 20:15", "%d.%m.%Y %H:%M").unwrap();
        for (text, wanted) in [
            ("завтра в 9", "27.12.2026 09:00"),
            ("Сегодня 21:30", "26.12.2026 21:30"),
            ("в понедельник", "28.12.2026 --"),
            ("в субботу в 9 вечера", "02.01.2027 21:00"),
            ("28.12 в 18:30", "28.12.2026 18:30"),
            ("28.12", "28.12.2026 --"),
            ("15 января 10:00", "15.01.2027 10:00"),
            ("1 марта 2028", "01.03.2028 --"),
            ("через неделю", "02.01.2027 --"),
            ("через 3 дня в 12", "29.12.2026 12:00"),
            ("через 2 часа", "26.12.2026 22:15"),
            ("9:00", "27.12.2026 09:00"),
            ("22", "26.12.2026 22:00"),
        ] {
            let (date, time) = read_words(text, now).unwrap_or_else(|| panic!("{text}"));
            let shown = format!(
                "{} {}",
                date.format("%d.%m.%Y"),
                time.map_or("--".to_owned(), show_time)
            );
            assert_eq!(shown, wanted, "{text}");
        }
        for text in [
            "",
            "скоро",
            "завтра в 25",
            "32.12",
            "31 февраля",
            "через",
            "вечера",
        ] {
            assert_eq!(read_words(text, now), None, "{text}");
        }
        assert_eq!(
            show_date(now.date() + Days::new(1), now.date()),
            "завтра, 27 декабря"
        );
        assert_eq!(
            show_date(now.date() + Days::new(20), now.date()),
            "15 января 2027"
        );
    }
}

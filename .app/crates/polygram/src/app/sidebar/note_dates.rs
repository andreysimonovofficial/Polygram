//! Даты в тексте заметки: `[@29 декабря](polygram:date/2026-12-29)`, несколько дней — `date/2026-12-28..2026-12-30`.

use chrono::{Datelike, Days, NaiveDate};
use egui::{CornerRadius, Frame, Id, Key, Margin, Order, Rect, Stroke, Ui, Vec2};

use super::{day::MONTHS, note_orders, note_text, style};
use crate::app::calendar::Span;

const DATE: &str = "date/";
const WORDS: [(&str, i64); 4] = [
    ("сегодня", 0),
    ("завтра", 1),
    ("вчера", -1),
    ("послезавтра", 2),
];

pub type Dates = (NaiveDate, NaiveDate);

/// Дни из отметки. `None` — это отметка узла.
pub fn of_mark(id: &str) -> Option<Dates> {
    let days = id.strip_prefix(DATE)?;
    let (from, to) = days.split_once("..").unwrap_or((days, days));
    let (from, to): Dates = (from.parse().ok()?, to.parse().ok()?);
    (from <= to).then_some((from, to))
}

pub fn is_date(id: &str) -> bool {
    id.starts_with(DATE)
}

/// «29 декабря», «28–30 декабря», «30 декабря – 2 января 2027».
pub fn say((from, to): Dates, today: NaiveDate) -> String {
    let day = |date: NaiveDate| format!("{} {}", date.day(), MONTHS[date.month0() as usize]);
    let year = if to.year() == today.year() {
        String::new()
    } else {
        format!(" {}", to.year())
    };
    if from == to {
        format!("{}{year}", day(to))
    } else if (from.year(), from.month()) == (to.year(), to.month()) {
        format!("{}–{}{year}", from.day(), day(to))
    } else {
        format!("{} – {}{year}", day(from), day(to))
    }
}

pub fn mark((from, to): Dates, today: NaiveDate) -> String {
    let id = if from == to {
        format!("{DATE}{from}")
    } else {
        format!("{DATE}{from}..{to}")
    };
    note_orders::mark(&id, &say((from, to), today))
}

/// Что предложить после «@».
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub label: String,
    pub dates: Dates,
    /// Сразу открыть календарь.
    pub pick: bool,
}

pub fn offers(query: &str, today: NaiveDate) -> Vec<Offer> {
    let query = query.trim().to_lowercase();
    let shifted = |days: i64| {
        today
            .checked_add_signed(chrono::Duration::days(days))
            .unwrap_or(today)
    };
    let word = |(name, days): (&str, i64)| {
        let date = shifted(days);
        let name: String = name[..2].to_uppercase() + &name[2..];
        Offer {
            label: format!("{name}, {}", say((date, date), today)),
            dates: (date, date),
            pick: false,
        }
    };
    let calendar = Offer {
        label: "Выбрать дату".to_owned(),
        dates: (today, today),
        pick: true,
    };
    if query.is_empty() {
        return vec![word(WORDS[0]), word(WORDS[1]), calendar];
    }
    if let Some(dates) = read(&query, today) {
        return vec![Offer {
            label: say(dates, today),
            dates,
            pick: false,
        }];
    }
    if query.chars().count() < 3 {
        return Vec::new();
    }
    let mut found: Vec<Offer> = WORDS
        .into_iter()
        .filter(|(name, _)| name.starts_with(&query))
        .map(word)
        .collect();
    found.extend(
        ["дата", "выбрать дату", "календарь"]
            .iter()
            .any(|name| name.starts_with(&query))
            .then_some(calendar),
    );
    found
}

/// Набранная дата: «29 дек», «29.12», «29.12.2026», «5–9 января».
fn read(query: &str, today: NaiveDate) -> Option<Dates> {
    if let Ok(date) = query.parse::<NaiveDate>() {
        return Some((date, date));
    }
    let (first, last) = query
        .split_once(['-', '–', '—'])
        .map_or((None, query), |(first, last)| {
            (Some(first.trim()), last.trim())
        });
    let to = one(last, today)?;
    let from = match first {
        None => to,
        Some(first) => match first.parse::<u32>() {
            Ok(day) => to.with_day(day)?,
            Err(_) => one(first, to)?,
        },
    };
    (from <= to).then_some((from, to))
}

/// Один день. Год без указания — тот, где день ближе всего к `near`.
fn one(text: &str, near: NaiveDate) -> Option<NaiveDate> {
    let mut parts = text
        .split(|sign: char| sign == '.' || sign.is_whitespace())
        .filter(|part| !part.is_empty());
    let day: u32 = parts.next()?.parse().ok()?;
    let month = parts.next()?;
    let month = match month.parse::<u32>() {
        Ok(number) => number,
        Err(_) if month.chars().count() >= 3 => {
            MONTHS.iter().position(|name| name.starts_with(month))? as u32 + 1
        }
        Err(_) => return None,
    };
    let year = parts.next().map(str::parse::<i32>).transpose().ok()?;
    if parts.next().is_some() {
        return None;
    }
    match year {
        Some(year) => {
            NaiveDate::from_ymd_opt(if year < 100 { year + 2000 } else { year }, month, day)
        }
        None => (-1..=1)
            .filter_map(|shift| NaiveDate::from_ymd_opt(near.year() + shift, month, day))
            .min_by_key(|date| (*date - near).num_days().abs()),
    }
}

/// Строка заметки с датой.
#[derive(Clone, Debug, PartialEq)]
pub struct Dated {
    pub dates: Dates,
    pub line: String,
}

pub fn dated(text: &str) -> Vec<Dated> {
    if !text.contains("(polygram:date/") {
        return Vec::new();
    }
    let mut found = Vec::new();
    for line in note_text::parse(text) {
        let marks: Vec<_> = note_orders::mentions(&line)
            .filter_map(|(range, id)| Some((range, of_mark(id)?)))
            .collect();
        if marks.is_empty() {
            continue;
        }
        let mut rest = text[line.range.clone()].to_owned();
        for (range, _) in marks.iter().rev() {
            rest.replace_range(
                range.start - line.range.start..range.end - line.range.start,
                "",
            );
        }
        let words = note_orders::plain(&rest)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let words = words
            .trim_matches(|sign: char| " ,;:–—-".contains(sign))
            .to_owned();
        found.extend(marks.into_iter().map(|(_, dates)| Dated {
            dates,
            line: words.clone(),
        }));
    }
    found
}

/// Отбор заметок по датам.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Term {
    Day,
    #[default]
    Week,
    Month,
    All,
    Own,
}

impl Term {
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Day, "Сегодня"),
        (Self::Week, "7 дней"),
        (Self::Month, "30 дней"),
        (Self::All, "Все"),
        (Self::Own, "Свой срок"),
    ];

    fn dates(self, own: Option<Dates>, today: NaiveDate) -> Option<Dates> {
        let ahead = |days| (today, today + Days::new(days));
        match self {
            Self::Day => Some(ahead(0)),
            Self::Week => Some(ahead(6)),
            Self::Month => Some(ahead(29)),
            Self::All => None,
            Self::Own => own,
        }
    }

    /// Нужные строки: сначала идущие и будущие, ближние выше, затем прошедшие, недавние выше.
    pub fn choose<'a, T>(
        self,
        own: Option<Dates>,
        today: NaiveDate,
        all: impl Iterator<Item = (&'a Dated, T)>,
    ) -> Vec<(&'a Dated, T)> {
        let term = self.dates(own, today);
        let mut found: Vec<_> = all
            .filter(|(dated, _)| {
                term.is_none_or(|(from, to)| dated.dates.0 <= to && dated.dates.1 >= from)
            })
            .collect();
        found.sort_by_key(|(dated, _)| {
            let (from, to) = dated.dates;
            if to < today {
                (true, (today - to).num_days())
            } else {
                (false, (from - today).num_days().max(-1))
            }
        });
        found
    }
}

/// Открытый календарь отметки: место отметки в тексте и выбор.
#[derive(Clone, Default)]
struct Open {
    start: usize,
    span: Span,
    /// Нажатие, которое открыло календарь, его не закрывает.
    fresh: bool,
}

pub(super) fn open(ctx: &egui::Context, id: Id, start: usize) {
    ctx.data_mut(|data| {
        data.insert_temp(
            id.with("date"),
            Open {
                start,
                fresh: true,
                ..Open::default()
            },
        )
    });
    ctx.request_repaint();
}

/// Где в тексте стоит отметка, чей календарь открыт.
pub(super) fn opened(ctx: &egui::Context, id: Id) -> Option<usize> {
    ctx.data(|data| data.get_temp::<Open>(id.with("date")))
        .map(|open| open.start)
}

/// Календарь у отметки даты. `true` — дату в тексте поменяли.
pub(super) fn show(ui: &Ui, id: Id, text: &mut String, chip: Rect, today: NaiveDate) -> bool {
    const SIZE: Vec2 = Vec2::new(290.0, 372.0);
    let key = id.with("date");
    let Some(mut open) = ui.data(|data| data.get_temp::<Open>(key)) else {
        return false;
    };
    let close = || ui.data_mut(|data| data.remove::<Open>(key));
    let Some((range, dates)) = note_orders::mention_at(text, open.start)
        .and_then(|(range, mark)| Some((range, of_mark(&mark)?)))
    else {
        // Отметку стёрли.
        close();
        return false;
    };
    let screen = ui.ctx().content_rect();
    let under = chip.bottom() + 6.0 + SIZE.y <= screen.bottom();
    let top = if under {
        chip.bottom() + 6.0
    } else {
        (chip.top() - 6.0 - SIZE.y).max(8.0)
    };
    let pos = egui::pos2(
        chip.left().min(screen.right() - SIZE.x - 40.0).max(8.0),
        top,
    );
    let area = egui::Area::new(key)
        .order(Order::Foreground)
        .fixed_pos(pos)
        .constrain(true)
        .show(ui.ctx(), |ui| {
            let frame = Frame::new()
                .fill(style::PAUSE_BG)
                .stroke(Stroke::new(1.0, style::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(14));
            frame
                .show(ui, |ui| {
                    ui.set_width(SIZE.x);
                    open.span.ui(ui, Some(dates), today)
                })
                .inner
        });
    let outside = ui.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|pos| !area.response.rect.contains(pos))
    });
    let changed = area.inner.map(|(dates, done)| {
        text.replace_range(range, &mark(dates, today));
        done
    });
    if changed == Some(true)
        || outside && !open.fresh
        || ui.input(|input| input.key_pressed(Key::Escape))
    {
        close();
    } else {
        open.fresh = false;
        ui.data_mut(|data| data.insert_temp(key, open));
    }
    changed.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn typed_dates_are_understood() {
        let today = day(2026, 12, 29);
        let one = |date| Some((date, date));
        for (text, dates) in [
            ("29 дек", one(day(2026, 12, 29))),
            ("1 января", one(day(2027, 1, 1))),
            ("3.12", one(day(2026, 12, 3))),
            ("3.12.2025", one(day(2025, 12, 3))),
            ("5-9 янв", Some((day(2027, 1, 5), day(2027, 1, 9)))),
            ("30 дек – 2 янв", Some((day(2026, 12, 30), day(2027, 1, 2)))),
            ("370", None),
            ("29", None),
            ("31 фев", None),
            ("Маркетинг", None),
            ("9-5 янв", None),
        ] {
            assert_eq!(read(&text.to_lowercase(), today), dates, "{text}");
        }
        let labels = |query: &str| {
            offers(query, today)
                .into_iter()
                .map(|offer| offer.label)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            labels(""),
            ["Сегодня, 29 декабря", "Завтра, 30 декабря", "Выбрать дату"]
        );
        assert_eq!(labels("Завт"), ["Завтра, 30 декабря"]);
        assert!(
            labels("За").is_empty() && labels("Мар").is_empty(),
            "имена отделов дата не заслоняет"
        );
    }

    #[test]
    fn dates_are_collected_from_lines_and_past_ones_are_found() {
        let today = day(2026, 12, 29);
        let text = format!(
            "План\n- [ ] Снять ролик {}\nРепетиция {}: дома\n{}\nСтарое {}\n[@Склад](polygram:370)",
            mark((today, today), today),
            mark((day(2026, 12, 28), day(2026, 12, 30)), today),
            mark((day(2027, 1, 1), day(2027, 1, 1)), today),
            mark((day(2026, 11, 3), day(2026, 11, 3)), today)
        );
        assert!(
            text.contains("[@28–30 декабря](polygram:date/2026-12-28..2026-12-30)")
                && text.contains("@1 января 2027")
        );
        let all = dated(&text);
        let lines = |term: Term, own| {
            term.choose(own, today, all.iter().map(|dated| (dated, ())))
                .into_iter()
                .map(|(dated, ())| dated.line.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(lines(Term::Day, None), ["Репетиция : дома", "Снять ролик"]);
        assert_eq!(
            lines(Term::Week, None),
            ["Репетиция : дома", "Снять ролик", ""]
        );
        assert_eq!(lines(Term::All, None).last(), Some(&"Старое"));
        assert_eq!(
            lines(Term::Own, Some((day(2026, 11, 1), day(2026, 11, 30)))),
            ["Старое"]
        );
        assert_eq!(note_orders::marked(&text), ["370"], "дата — не узел");
    }
}

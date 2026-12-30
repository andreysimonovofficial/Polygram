//! Регулярный запуск: правило повтора и ближайший момент по местным часам.

use chrono::{DateTime, Datelike, Days, Duration, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};

pub const EVERY_DAY: u8 = 0b111_1111;
pub const WORK_DAYS: u8 = 0b001_1111;
/// Чаще агент не успел бы закончить работу.
pub const MIN_MINUTES: u32 = 5;
const MAX_MINUTES: u32 = 60 * 24 * 31;
const DAY_NAMES: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Every {
    Minutes(u32),
    /// Дни недели: младший бит — понедельник.
    Week(u8),
    /// День месяца; в коротком месяце — его последний день.
    Month(u8),
}

/// Как дата и срок, момент хранит местные часы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repeat {
    pub every: Every,
    /// Время дня в минутах; у повтора по минутам — сдвиг от начала суток.
    pub at: u16,
    pub next: DateTime<Utc>,
}

impl Repeat {
    /// Повтор, который впервые наступит после `now`.
    pub fn after(every: Every, at: u16, now: DateTime<Utc>) -> Self {
        // Отсчёт от начала суток: «каждые 3 ч» это 0:00, 3:00, 6:00, а не «три часа от этой минуты».
        let start =
            now.date_naive().and_time(NaiveTime::MIN).and_utc() + Duration::minutes(i64::from(at));
        let mut repeat = Self {
            every,
            at: at.min(24 * 60 - 1),
            next: start,
        };
        repeat.next = repeat.following(now);
        repeat
    }

    /// Правило словами, как его показывает карта: «каждый день в 09:00», «пн, ср в 10:30»,
    /// «по будням в 9», «15-го числа в 12:00», «каждые 3 ч», «каждые 30 мин».
    pub fn parse(text: &str, now: DateTime<Utc>) -> Option<Self> {
        let text = text.trim().to_lowercase();
        if let Some(minute) = text.strip_prefix("каждый час") {
            let at = match minute.trim().strip_prefix("в :") {
                Some(minute) => minute.parse().ok().filter(|minute| *minute < 60)?,
                None if minute.trim().is_empty() => 0,
                None => return None,
            };
            return Some(Self::after(Every::Minutes(60), at, now));
        }
        if let Some(step) = text
            .strip_prefix("каждые ")
            .or_else(|| text.strip_prefix("каждый "))
            .filter(|step| step.starts_with(|sign: char| sign.is_ascii_digit()))
        {
            let digits = step.trim_start_matches(|sign: char| sign.is_ascii_digit());
            let number: u32 = step[..step.len() - digits.len()].parse().ok()?;
            let minutes = match digits.trim() {
                unit if unit.starts_with('ч') => number.checked_mul(60)?,
                unit if unit.starts_with('м') => number,
                _ => return None,
            };
            return (MIN_MINUTES..=MAX_MINUTES)
                .contains(&minutes)
                .then(|| Self::after(Every::Minutes(minutes), 0, now));
        }
        let (days, time) = text.rsplit_once(" в ")?;
        let (hour, minute) = time.trim().split_once(':').unwrap_or((time.trim(), "0"));
        let (hour, minute): (u16, u16) = (hour.parse().ok()?, minute.parse().ok()?);
        if hour > 23 || minute > 59 {
            return None;
        }
        let every = match days.trim() {
            "каждый день" | "ежедневно" => Every::Week(EVERY_DAY),
            "по будням" | "каждый будний день" => Every::Week(WORK_DAYS),
            days if days.starts_with(|sign: char| sign.is_ascii_digit()) => {
                let number: u8 = days
                    .split(|sign: char| !sign.is_ascii_digit())
                    .next()?
                    .parse()
                    .ok()?;
                Every::Month(Some(number).filter(|day| (1..=31).contains(day))?)
            }
            days => {
                let named = days
                    .split([',', ' '])
                    .filter(|day| !day.is_empty())
                    .try_fold(0, |set, day| {
                        Some(set | 1 << DAY_NAMES.iter().position(|name| *name == day)?)
                    })?;
                Every::Week(Some(named).filter(|days| *days != 0)?)
            }
        };
        Some(Self::after(every, hour * 60 + minute, now))
    }

    /// Ближайший момент строго после `now`. Пропущенные запуски не накапливаются.
    pub fn following(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        if let Every::Minutes(minutes) = self.every {
            let step = Duration::minutes(i64::from(minutes.max(1)));
            let missed = (now - self.next).num_minutes().max(0) / step.num_minutes();
            let next = self.next + Duration::minutes(missed * step.num_minutes());
            return if next > now { next } else { next + step };
        }
        let time = NaiveTime::from_num_seconds_from_midnight_opt(u32::from(self.at) * 60, 0)
            .unwrap_or_default();
        let today = now.date_naive();
        (0..=62)
            .filter_map(|shift| today.checked_add_days(Days::new(shift)))
            .filter(|date| self.falls_on(*date))
            .map(|date| date.and_time(time).and_utc())
            .find(|moment| *moment > now)
            .unwrap_or(now + Duration::days(1))
    }

    fn falls_on(&self, date: NaiveDate) -> bool {
        match self.every {
            Every::Minutes(_) => true,
            // Пустой набор дней значил бы «никогда»: читаем его как каждый день.
            Every::Week(days) => {
                days & EVERY_DAY == 0 || days >> date.weekday().num_days_from_monday() & 1 == 1
            }
            Every::Month(day) => {
                let last = date
                    .checked_add_days(Days::new(1))
                    .is_none_or(|next| next.month() != date.month());
                let day = u32::from(day.clamp(1, 31));
                date.day() == day || last && date.day() < day
            }
        }
    }
}

impl std::fmt::Display for Repeat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let time = format!("{:02}:{:02}", self.at / 60, self.at % 60);
        match self.every {
            Every::Minutes(60) if self.at % 60 > 0 => {
                write!(f, "каждый час в :{:02}", self.at % 60)
            }
            Every::Minutes(60) => write!(f, "каждый час"),
            Every::Minutes(minutes) if minutes % 60 == 0 && minutes > 0 => {
                write!(f, "каждые {} ч", minutes / 60)
            }
            Every::Minutes(minutes) => write!(f, "каждые {minutes} мин"),
            Every::Week(days) if days & EVERY_DAY == 0 || days & EVERY_DAY == EVERY_DAY => {
                write!(f, "каждый день в {time}")
            }
            Every::Week(WORK_DAYS) => write!(f, "по будням в {time}"),
            Every::Week(days) => {
                let names: Vec<_> = (0..7)
                    .filter(|day| days >> day & 1 == 1)
                    .map(|day| DAY_NAMES[day])
                    .collect();
                write!(f, "{} в {time}", names.join(", "))
            }
            Every::Month(day) => write!(f, "{day}-го числа в {time}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        chrono::NaiveDateTime::parse_from_str(text, "%d.%m.%Y %H:%M")
            .unwrap()
            .and_utc()
    }

    #[test]
    fn the_next_moment_follows_the_rule() {
        let next = |every, minutes, now: &str| Repeat::after(every, minutes, at(now)).next;
        // 26.12.2026 — суббота.
        assert_eq!(
            next(Every::Week(EVERY_DAY), 540, "26.12.2026 08:00"),
            at("26.12.2026 09:00")
        );
        assert_eq!(
            next(Every::Week(EVERY_DAY), 540, "26.12.2026 09:00"),
            at("27.12.2026 09:00")
        );
        assert_eq!(
            next(Every::Week(WORK_DAYS), 540, "26.12.2026 08:00"),
            at("28.12.2026 09:00")
        );
        assert_eq!(
            next(Every::Month(31), 0, "01.02.2027 00:00"),
            at("28.02.2027 00:00")
        );
        assert_eq!(
            next(Every::Minutes(180), 0, "26.12.2026 08:00"),
            at("26.12.2026 09:00")
        );
    }

    #[test]
    fn the_rule_reads_back_from_its_own_words() {
        let now = at("26.12.2026 08:00");
        for every in [
            Every::Week(EVERY_DAY),
            Every::Week(WORK_DAYS),
            Every::Week(0b100_0001),
            Every::Month(15),
            Every::Minutes(180),
            Every::Minutes(45),
        ] {
            let repeat = Repeat::after(
                every,
                if matches!(every, Every::Minutes(_)) {
                    0
                } else {
                    570
                },
                now,
            );
            assert_eq!(
                Repeat::parse(&repeat.to_string(), now),
                Some(repeat),
                "{repeat}"
            );
        }
        assert_eq!(
            Repeat::parse("По будням в 9", now).unwrap().to_string(),
            "по будням в 09:00"
        );
        for wrong in [
            "",
            "каждые 1 мин",
            "каждый день",
            "каждый день в 25",
            "32-го числа в 9",
            "завтра в 9",
            "каждые 99999999 ч",
        ] {
            assert_eq!(Repeat::parse(wrong, now), None, "{wrong}");
        }
    }

    #[test]
    fn missed_moments_do_not_pile_up() {
        let mut repeat = Repeat::after(Every::Minutes(60), 0, at("26.12.2026 08:00"));
        repeat.next = repeat.following(at("26.12.2026 15:30"));
        assert_eq!(repeat.next, at("26.12.2026 16:00"));
        assert_eq!(repeat.to_string(), "каждый час");
        assert_eq!(
            Repeat::after(Every::Week(0b101), 545, at("26.12.2026 08:00")).to_string(),
            "пн, ср в 09:05"
        );
    }
}

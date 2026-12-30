//! Черновик показателя: то, что человек видит в окне, и значение, которое из этого получится.

use crate::app::calendar::DAYS;
use crate::app::controls;
use chrono::{DateTime, NaiveTime, Timelike, Utc};
use egui::{vec2, Ui};
use egui_lucide::Lucide;
use polygram_canvas::modal::MODAL_TEXT;
use polygram_core::{
    formula::number_kind,
    repeat::{EVERY_DAY, WORK_DAYS},
    types::local_clock,
    Direction, Engine, Every, MetricKind, MetricValue, Repeat,
};

use super::{
    kinds::{metric_kind_icon, parse_metric_value},
    kit::{heading, note, row},
    moment::{clock, show_date, show_time, Moment},
};
use crate::app::sidebar::style;

const KINDS: [(MetricKind, &str); 8] = [
    (MetricKind::Number, "Число"),
    (MetricKind::Percentage, "Процент"),
    (MetricKind::Text, "Текст"),
    (MetricKind::Binary, "Флажок"),
    (MetricKind::Date, "Дата"),
    (MetricKind::Duration, "Длительность"),
    (MetricKind::Deadline, "Срок"),
    (MetricKind::Repeat, "Повтор"),
];
/// Больше кнопок окно превращают в стену названий.
const SUGGESTED: usize = 8;
const UNITS: [&str; 6] = ["$", "€", "₴", "шт", "кг", "ч"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum From {
    #[default]
    Me,
    Agent,
    Formula,
}

#[derive(Clone, Debug)]
pub struct Draft {
    pub name: String,
    pub description: String,
    pub kind: MetricKind,
    pub unit: String,
    pub from: From,
    pub formula: String,
    /// Запрос больше не берёт число из сервиса.
    pub leaves_service: bool,
    /// Число, процент и текст, как их напечатал человек.
    text: String,
    flag: Option<bool>,
    minutes: Option<i64>,
    moment: Moment,
    repeat: Repeating,
    /// Прежнее значение: нетронутое остаётся точным, даже если на экране оно округлено.
    original: Option<(MetricValue, Box<Draft>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rhythm {
    Minutes(u32),
    Day,
    Work,
    Week,
    Month,
}

#[derive(Clone, Debug, PartialEq)]
struct Repeating {
    rhythm: Rhythm,
    days: u8,
    day: u8,
    time: Option<NaiveTime>,
    clock: String,
}

impl Repeating {
    fn new(repeat: Option<&Repeat>) -> Self {
        let at = repeat.map_or(9 * 60, |repeat| u32::from(repeat.at));
        let time = NaiveTime::from_hms_opt(at / 60, at % 60, 0);
        let (mut days, mut day) = (1, 1);
        let rhythm = match repeat.map(|repeat| repeat.every) {
            None => Rhythm::Day,
            Some(Every::Minutes(minutes)) => Rhythm::Minutes(minutes),
            Some(Every::Week(set)) if set & EVERY_DAY == EVERY_DAY || set & EVERY_DAY == 0 => {
                Rhythm::Day
            }
            Some(Every::Week(WORK_DAYS)) => Rhythm::Work,
            Some(Every::Week(set)) => {
                days = set;
                Rhythm::Week
            }
            Some(Every::Month(number)) => {
                day = number;
                Rhythm::Month
            }
        };
        Self {
            rhythm,
            days,
            day,
            time,
            clock: time.map(show_time).unwrap_or_default(),
        }
    }

    fn repeat(&self, now: DateTime<Utc>) -> Repeat {
        let every = match self.rhythm {
            Rhythm::Minutes(minutes) => Every::Minutes(minutes),
            Rhythm::Day => Every::Week(EVERY_DAY),
            Rhythm::Work => Every::Week(WORK_DAYS),
            Rhythm::Week => Every::Week(self.days),
            Rhythm::Month => Every::Month(self.day),
        };
        let time = self.time.unwrap_or_default();
        let at = time.hour() * 60 + time.minute();
        Repeat::after(
            every,
            if matches!(self.rhythm, Rhythm::Minutes(_)) {
                at % 60
            } else {
                at
            } as u16,
            now,
        )
    }

    fn ui(&mut self, ui: &mut Ui) {
        row(ui, |ui| {
            for (text, rhythm) in [
                ("Каждый час", Rhythm::Minutes(60)),
                ("Каждый день", Rhythm::Day),
                ("По будням", Rhythm::Work),
                ("По неделям", Rhythm::Week),
                ("Раз в месяц", Rhythm::Month),
            ] {
                if controls::tab(ui, text, self.rhythm == rhythm) {
                    self.rhythm = rhythm;
                }
            }
        });
        match self.rhythm {
            Rhythm::Week => row(ui, |ui| {
                for (index, day) in DAYS.iter().enumerate() {
                    if controls::tab(ui, day, self.days >> index & 1 == 1)
                        && self.days ^ 1 << index != 0
                    {
                        self.days ^= 1 << index;
                    }
                }
            }),
            Rhythm::Month => row(ui, |ui| {
                for day in 1..=31 {
                    if crate::app::controls::day(
                        ui,
                        &day.to_string(),
                        self.day == day,
                        vec2(38.0, 28.0),
                    )
                    .clicked()
                    {
                        self.day = day;
                    }
                }
            }),
            _ => {}
        }
        let now = local_clock(Utc::now());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            ui.vertical(|ui| {
                if let Rhythm::Minutes(minutes) = self.rhythm {
                    ui.set_width(158.0);
                    if minutes != 60 {
                        note(
                            ui,
                            format!("Сейчас {}", Repeat::after(Every::Minutes(minutes), 0, now)),
                        );
                    }
                    row(ui, |ui| {
                        for minute in [0, 15, 30] {
                            let picked = self.time.is_some_and(|time| time.minute() == minute);
                            if controls::day(
                                ui,
                                &format!(":{minute:02}"),
                                picked,
                                vec2(46.0, controls::HEIGHT),
                            )
                            .clicked()
                            {
                                self.time = self.time.unwrap_or_default().with_minute(minute);
                            }
                        }
                    });
                } else {
                    clock(ui, &mut self.time, &mut self.clock);
                }
            });
            ui.vertical(|ui| {
                note(ui, "Ближайшие запуски");
                let mut repeat = self.repeat(now);
                for index in 0..3 {
                    let line = format!(
                        "{}, {}",
                        show_date(repeat.next.date_naive(), now.date_naive()),
                        show_time(repeat.next.time())
                    );
                    let font = if index == 0 {
                        style::semibold(14.0)
                    } else {
                        style::regular(14.0)
                    };
                    ui.label(egui::RichText::new(line).font(font));
                    repeat.next = repeat.following(repeat.next);
                }
                ui.add_space(8.0);
                note(
                    ui,
                    "Когда наступило время и готов весь Запрос, процесс начинает работу сам.",
                );
            });
        });
    }
}

impl Draft {
    pub fn new(kind: MetricKind) -> Self {
        Self {
            name: String::new(),
            description: String::new(),
            kind,
            unit: String::new(),
            from: From::Me,
            formula: String::new(),
            leaves_service: false,
            text: String::new(),
            flag: None,
            minutes: None,
            moment: Moment::default(),
            repeat: Repeating::new(None),
            original: None,
        }
    }

    pub fn of(kind: MetricKind, value: &MetricValue, unit: String) -> Self {
        let mut draft = Self {
            unit,
            ..Self::new(kind)
        };
        match value {
            MetricValue::Null => {}
            MetricValue::Binary(flag) => draft.flag = Some(*flag),
            MetricValue::Duration(milliseconds) => draft.minutes = Some(milliseconds / 60_000),
            MetricValue::Date(moment) => {
                let time = Some(moment.time()).filter(|time| *time != NaiveTime::MIN);
                draft.moment = Moment::new(Some(moment.date_naive()), time);
            }
            MetricValue::Deadline(moment) => {
                draft.moment = Moment::new(Some(moment.date_naive()), Some(moment.time()))
            }
            MetricValue::Repeat(repeat) => draft.repeat = Repeating::new(Some(repeat)),
            MetricValue::Percentage(value) => draft.text = MetricValue::Number(*value).to_string(),
            _ => draft.text = value.to_string(),
        }
        draft
    }

    /// Запоминает исходное состояние, чтобы сохранение без правок ничего не изменило.
    pub fn keep_original(mut self, value: MetricValue) -> Self {
        let shown = Box::new(self.clone());
        self.original = Some((value, shown));
        self
    }

    pub fn value(&self) -> Result<MetricValue, String> {
        if let Some((value, shown)) = &self.original {
            let untouched = self.text == shown.text
                && self.flag == shown.flag
                && self.minutes == shown.minutes
                && self.moment.value() == shown.moment.value()
                && self.repeat == shown.repeat;
            if untouched {
                return Ok(value.clone());
            }
        }
        let moment = || self.moment.value().map(|moment| moment.and_utc());
        Ok(match self.kind {
            MetricKind::Binary => self.flag.map_or(MetricValue::Null, MetricValue::Binary),
            MetricKind::Duration => self.minutes.map_or(MetricValue::Null, |minutes| {
                MetricValue::Duration(minutes * 60_000)
            }),
            MetricKind::Date => moment().map_or(MetricValue::Null, MetricValue::Date),
            MetricKind::Deadline => moment().map_or(MetricValue::Null, MetricValue::Deadline),
            MetricKind::Repeat => MetricValue::Repeat(self.repeat.repeat(local_clock(Utc::now()))),
            _ if self.text.trim().is_empty() => MetricValue::Null,
            kind => match parse_metric_value(&self.text, kind) {
                MetricValue::Null => {
                    return Err("Здесь нужно число, например 1240 или 19,99".to_owned())
                }
                value => value,
            },
        })
    }

    /// Введённое переходит в новый тип, если в нём что-то значит: текст «5 шт.» становится числом 5.
    pub(super) fn change_kind(&mut self, kind: MetricKind) {
        let value = self.value().unwrap_or(MetricValue::Null).converted(kind);
        let typed = Self::of(kind, &value, String::new());
        self.kind = kind;
        (self.text, self.flag, self.minutes, self.moment, self.repeat) = (
            typed.text,
            typed.flag,
            typed.minutes,
            typed.moment,
            typed.repeat,
        );
        // Прежнее точное значение принадлежало прежнему типу.
        if let Some((original, shown)) = &mut self.original {
            *original = value;
            (
                shown.text,
                shown.flag,
                shown.minutes,
                shown.moment,
                shown.repeat,
            ) = (
                self.text.clone(),
                self.flag,
                self.minutes,
                self.moment.clone(),
                self.repeat.clone(),
            );
        }
    }

    /// Восемь типов сеткой: виден весь выбор сразу.
    pub fn kinds_ui(&mut self, ui: &mut Ui, side: Direction) {
        let width = (ui.available_width() - 24.0) / 4.0;
        egui::Grid::new("metric_kinds")
            .num_columns(4)
            .spacing(vec2(8.0, 8.0))
            .min_col_width(width)
            .show(ui, |ui| {
                // Повтор запускает процесс, поэтому бывает только в Запросе.
                let kinds = KINDS
                    .iter()
                    .filter(|(kind, _)| side == Direction::Request || *kind != MetricKind::Repeat);
                for (index, (kind, title)) in kinds.enumerate() {
                    let picked = self.kind == *kind;
                    if controls::tile(
                        ui,
                        metric_kind_icon(*kind),
                        title,
                        picked,
                        vec2(width, 40.0),
                    )
                    .clicked()
                        && !picked
                    {
                        self.change_kind(*kind);
                        if self.from == From::Formula && !number_kind(*kind) {
                            self.from = From::Me;
                        }
                    }
                    if index % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
    }

    /// Откуда берётся значение. `true` — человек выбрал внешний сервис.
    pub fn from_ui(
        &mut self,
        ui: &mut Ui,
        side: Direction,
        service: Option<&str>,
        linked: bool,
    ) -> bool {
        if matches!(self.kind, MetricKind::Repeat | MetricKind::Deadline) {
            return false;
        }
        if side == Direction::Request {
            return self.supply_ui(ui, service, linked);
        }
        heading(ui, "Откуда значение");
        let mut open = false;
        row(ui, |ui| {
            for (text, from) in [("Ввожу сам", From::Me), ("Записывает агент", From::Agent)]
            {
                if controls::tab(ui, text, service.is_none() && self.from == from) {
                    self.from = from;
                }
            }
            open = controls::tab(
                ui,
                service.unwrap_or("Из сервиса"),
                service.is_some() && self.from != From::Formula,
            );
            if number_kind(self.kind) && controls::tab(ui, "Формула", self.from == From::Formula)
            {
                self.from = From::Formula;
            }
        });
        open
    }

    /// Откуда Запрос узнаёт, сколько уже есть: по связи на карте или из сервиса.
    fn supply_ui(&mut self, ui: &mut Ui, service: Option<&str>, linked: bool) -> bool {
        // Время наступает само.
        if self.kind == MetricKind::Date {
            return false;
        }
        heading(ui, "Откуда значение: сколько уже есть");
        let formula = self.from == From::Formula && number_kind(self.kind) && !linked;
        let from_service = service.is_some() && !self.leaves_service && !linked && !formula;
        let mut open = false;
        row(ui, |ui| {
            if controls::tab(ui, "По связи на карте", !from_service && !formula) {
                self.leaves_service = service.is_some();
                self.from = From::Me;
            }
            if !linked && controls::tab(ui, service.unwrap_or("Из сервиса"), from_service)
            {
                // Прежний сервис возвращается одним нажатием, повторное открывает выбор.
                open = !std::mem::take(&mut self.leaves_service) && self.from != From::Formula
                    || service.is_none();
                self.from = From::Me;
            }
            if !linked && number_kind(self.kind) && controls::tab(ui, "Формула", formula) {
                self.from = From::Formula;
                self.leaves_service = service.is_some();
            }
        });
        if linked {
            note(ui, "Число приходит по связи. Чтобы брать его из сервиса или считать формулой, уберите связь на карте.");
        }
        open
    }

    pub fn value_ui(
        &mut self,
        ui: &mut Ui,
        side: Direction,
        object: &str,
        engine: &Engine,
        service: bool,
    ) {
        let result = side == Direction::Result;
        if result && self.from == From::Formula && number_kind(self.kind) {
            self.formula_ui(ui, object, engine);
        } else if result && service && self.from != From::Formula {
            note(ui, "Значение приходит из сервиса само.");
        } else if result && self.from == From::Agent && !matches!(self.kind, MetricKind::Deadline) {
            note(
                ui,
                "Значение запишет агент процесса, когда закончит работу.",
            );
        } else {
            if !result && self.from == From::Formula && number_kind(self.kind) {
                self.formula_ui(ui, object, engine);
            }
            self.typed_ui(ui, side);
        }
        if self.kind == MetricKind::Number {
            self.unit_ui(ui);
        }
    }

    /// Одно поле без подписи не говорит, план это или факт.
    fn value_title(&self, side: Direction) -> &'static str {
        match (side, self.kind) {
            (_, MetricKind::Repeat) => "Когда начинать",
            (Direction::Request, MetricKind::Date | MetricKind::Deadline) => {
                "Когда наступит условие"
            }
            (Direction::Request, _) => "План: сколько нужно, чтобы процесс начал",
            (Direction::Result, MetricKind::Date | MetricKind::Deadline) => "Когда",
            (Direction::Result, _) => "Факт: сколько уже есть",
        }
    }

    fn typed_ui(&mut self, ui: &mut Ui, side: Direction) {
        heading(ui, self.value_title(side));
        match self.kind {
            MetricKind::Binary => row(ui, |ui| {
                for (text, flag) in [("Да", true), ("Нет", false)] {
                    if controls::tab(ui, text, self.flag == Some(flag)) {
                        self.flag = Some(flag);
                    }
                }
            }),
            MetricKind::Text => {
                ui.add(
                    controls::area(&mut self.text)
                        .desired_rows(4)
                        .hint_text("Текст"),
                );
            }
            MetricKind::Date => self.moment.ui(ui, true),
            MetricKind::Deadline => self.moment.ui(ui, false),
            MetricKind::Repeat => self.repeat.ui(ui),
            MetricKind::Duration => self.duration_ui(ui),
            MetricKind::Percentage => {
                ui.add(
                    controls::field(&mut self.text)
                        .font(style::semibold(26.0))
                        .hint_text("0"),
                );
                let mut value = match parse_metric_value(&self.text, MetricKind::Percentage) {
                    MetricValue::Percentage(value) => value.clamp(0.0, 100.0),
                    _ => 0.0,
                };
                if controls::slider(ui, &mut value, 0.0..=100.0).changed() {
                    self.text = MetricValue::Number(value).to_string();
                }
            }
            _ => {
                ui.add(
                    controls::field(&mut self.text)
                        .font(style::semibold(26.0))
                        .hint_text("0"),
                );
            }
        }
    }

    fn duration_ui(&mut self, ui: &mut Ui) {
        let minutes = self.minutes.unwrap_or(0);
        let mut next = minutes;
        row(ui, |ui| {
            for (value, unit, step) in [(minutes / 60, "ч", 60), (minutes % 60, "мин", 5)] {
                if controls::icon(ui, Lucide::Minus, "Меньше").clicked() {
                    next = (next - step).max(0);
                }
                ui.label(
                    egui::RichText::new(format!("{value} {unit}"))
                        .font(style::semibold(26.0))
                        .color(MODAL_TEXT),
                );
                if controls::icon(ui, Lucide::Plus, "Больше").clicked() {
                    next += step;
                }
                ui.add_space(8.0);
            }
        });
        row(ui, |ui| {
            for (text, value) in [
                ("15 мин", 15),
                ("30 мин", 30),
                ("1 час", 60),
                ("8 часов", 480),
                ("Сутки", 1440),
            ] {
                if controls::tab(ui, text, self.minutes == Some(value)) {
                    next = value;
                }
            }
        });
        if next != minutes {
            self.minutes = Some(next);
        }
    }

    fn unit_ui(&mut self, ui: &mut Ui) {
        heading(ui, "Единица измерения");
        row(ui, |ui| {
            for unit in UNITS {
                if controls::tab(ui, unit, self.unit == unit) {
                    self.unit = if self.unit == unit {
                        String::new()
                    } else {
                        unit.to_owned()
                    };
                }
            }
            let mut own = if UNITS.contains(&self.unit.as_str()) {
                String::new()
            } else {
                self.unit.clone()
            };
            let input = controls::field(&mut own)
                .desired_width(150.0)
                .hint_text("Своя, например км");
            if ui.add(input).changed() {
                self.unit = own;
            }
        });
        if self.from == From::Me {
            if let Ok(value @ MetricValue::Number(_)) = self.value() {
                note(
                    ui,
                    format!("На карте: {value} {}", self.unit.trim())
                        .trim_end()
                        .to_owned(),
                );
            }
        }
    }

    fn formula_ui(&mut self, ui: &mut Ui, object: &str, engine: &Engine) {
        ui.add(
            controls::field(&mut self.formula)
                .font(style::semibold(16.0))
                .hint_text("Баланс карты / Курс доллара"),
        );
        // Себя в формулу взять нельзя, поэтому собственного названия среди кнопок нет.
        let own = self
            .original
            .as_ref()
            .map_or("", |(_, shown)| shown.name.as_str());
        let names = engine.formula_names(object);
        let mut add = None;
        // Показателей на карте много: видны подходящие к набираемому слову, а пока его нет — первые.
        let word = self
            .formula
            .rsplit(['+', '-', '−', '*', '/', '(', ')'])
            .next()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let finished = names.iter().any(|name| name.label.to_lowercase() == word);
        let suits =
            |label: &str| word.is_empty() || finished || label.to_lowercase().contains(&word);
        row(ui, |ui| {
            for name in names
                .iter()
                .filter(|name| (own.is_empty() || name.label != own) && suits(&name.label))
                .take(SUGGESTED)
            {
                if controls::tab(ui, &name.label, false) {
                    if !word.is_empty() && !finished {
                        // Название заменяет недописанное слово.
                        let kept = self.formula.trim_end().chars().count()
                            - word
                                .chars()
                                .count()
                                .min(self.formula.trim_end().chars().count());
                        self.formula = self.formula.chars().take(kept).collect();
                    }
                    add = Some(name.label.clone());
                }
            }
            for sign in ["+", "−", "*", "/", "(", ")"] {
                if controls::tab(ui, sign, false) {
                    add = Some(sign.to_owned());
                }
            }
        });
        if let Some(add) = add {
            self.formula = format!("{} {add}", self.formula.trim_end())
                .trim_start()
                .to_owned();
        }
        if names.is_empty() {
            note(ui, "Сначала добавьте на карту показатели с числами.");
            return;
        }
        if self.formula.trim().is_empty() {
            note(ui, "Начните писать название показателя из любого процесса и поставьте между показателями знак.");
            return;
        }
        match engine.read_formula(object, &self.formula) {
            Err(error) => note(ui, error),
            Ok(stored) => match engine.formula_value(object, &stored, self.kind) {
                MetricValue::Null => note(ui, "Пока нет всех значений для расчёта."),
                value if self.kind == MetricKind::Number => note(
                    ui,
                    format!("Сейчас: {value} {}", self.unit.trim())
                        .trim_end()
                        .to_owned(),
                ),
                value => note(ui, format!("Сейчас: {value}")),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untouched_value_stays_exact_and_an_edited_one_is_read() {
        for (kind, value) in [
            (MetricKind::Number, MetricValue::Number(1.0 / 3.0)),
            (MetricKind::Duration, MetricValue::Duration(61_234)),
            (MetricKind::Percentage, MetricValue::Percentage(12.5)),
            (MetricKind::Text, MetricValue::Text("План".to_owned())),
            (
                MetricKind::Repeat,
                MetricValue::Repeat(Repeat::after(Every::Month(15), 600, Utc::now())),
            ),
        ] {
            let draft = Draft::of(kind, &value, String::new()).keep_original(value.clone());
            assert_eq!(draft.value(), Ok(value));
        }
        let mut draft = Draft::of(
            MetricKind::Number,
            &MetricValue::Number(5.0),
            "$".to_owned(),
        )
        .keep_original(MetricValue::Number(5.0));
        draft.text = "19,99".to_owned();
        assert_eq!(draft.value(), Ok(MetricValue::Number(19.99)));
        draft.text = "много".to_owned();
        assert!(draft.value().is_err());
        draft.text.clear();
        assert_eq!(draft.value(), Ok(MetricValue::Null));
    }

    #[test]
    fn a_repeat_is_edited_without_losing_its_rule() {
        let now = local_clock(Utc::now());
        for every in [
            Every::Minutes(180),
            Every::Minutes(60),
            Every::Week(0b101),
            Every::Week(WORK_DAYS),
            Every::Month(31),
        ] {
            let at = if matches!(every, Every::Minutes(_)) {
                15
            } else {
                555
            };
            let repeat = Repeat::after(every, at, now);
            assert_eq!(Repeating::new(Some(&repeat)).repeat(now), repeat);
        }
    }
}

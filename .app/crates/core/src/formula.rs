//! Формула показателя: значение, которое Polygram считает из других показателей.
//!
//! В карте хранится запись со стабильными ID — `{result/views} / {request/budget} * 100`, у показателя
//! другого Процесса — `{@028/result/rate}`,
//! поэтому переименование показателя формулу не ломает. Человек видит и пишет названия.

use crate::{
    engine::Engine,
    types::{Direction, EntryIx, MetricKind, MetricValue, NodeKind, ObjectIx},
};
use std::collections::{HashMap, HashSet};

const HOUR: f64 = 3_600_000.0;

/// Показатель, который можно взять в формулу.
#[derive(Clone, Debug, PartialEq)]
pub struct FormulaName {
    pub label: String,
    pub entry: EntryIx,
    key: String,
    /// Название без Процесса в скобках.
    title: String,
    direction: Direction,
}

impl Engine {
    /// Числовые показатели: сначала своего Процесса, затем всей карты. У чужих в скобках стоит их Процесс.
    pub fn formula_names(&self, object: &str) -> Vec<FormulaName> {
        let Some(process) = self.hier.find_object(object) else {
            return Vec::new();
        };
        let titles: HashMap<EntryIx, &str> = self
            .hier
            .objects
            .iter()
            .filter(|object| object.alive)
            .filter_map(|object| Some((object.entry_ix?, object.name.as_str())))
            .collect();
        let title = |entry: EntryIx| {
            titles.get(&entry).map_or_else(
                || {
                    self.hier
                        .metric_def(self.hier.object_metric(entry).metric_def)
                        .name
                        .clone()
                },
                |title| (*title).to_owned(),
            )
        };
        let own: Vec<EntryIx> = [Direction::Result, Direction::Request]
            .into_iter()
            .flat_map(|side| self.process_entries(process, side))
            .collect();
        let mut others: Vec<EntryIx> = self
            .hier
            .live_object_metrics()
            .filter(|entry| !own.contains(entry))
            .collect();
        others.sort_by_key(|entry| {
            (
                self.hier.object_metric(*entry).direction == Direction::Request,
                entry.0,
            )
        });
        let mut names: Vec<FormulaName> = Vec::new();
        let mut taken = HashSet::new();
        let mut add = |label: String, entry: EntryIx, key: String| {
            if !label.trim().is_empty() && taken.insert(label.to_lowercase()) {
                names.push(FormulaName {
                    label,
                    entry,
                    key,
                    title: title(entry),
                    direction: self.hier.object_metric(entry).direction,
                });
                return true;
            }
            false
        };
        for entry in own
            .into_iter()
            .filter(|entry| number_kind(self.kind_of(*entry)))
        {
            let meta = self.hier.object_metric(entry);
            let key = key(meta.direction, &meta.ext_id);
            if !add(title(entry), entry, key.clone()) && meta.direction == Direction::Request {
                add(format!("{} (Запрос)", title(entry)), entry, key);
            }
        }
        for entry in others
            .into_iter()
            .filter(|entry| number_kind(self.kind_of(*entry)))
        {
            let meta = self.hier.object_metric(entry);
            let holder = self.hier.object(self.holder(entry));
            let key = far_key(&holder.id, meta.direction, &meta.ext_id);
            let side = if meta.direction == Direction::Request {
                "Запрос, "
            } else {
                ""
            };
            let label = format!("{} ({side}{})", title(entry), holder.name);
            if !add(label, entry, key.clone()) {
                // Два процесса с одинаковым названием различает номер.
                add(
                    format!("{} ({side}{} {})", title(entry), holder.name, holder.id),
                    entry,
                    key,
                );
            }
        }
        names
    }

    /// Названия, которые написал человек, превращает в запись со стабильными ID.
    pub fn read_formula(&self, object: &str, text: &str) -> Result<String, String> {
        let names = self.formula_names(object);
        let mut rest = text.trim().trim_start_matches('=').trim_start();
        let mut stored = String::new();
        while let Some(sign) = rest.chars().next() {
            let named = names
                .iter()
                .filter_map(|name| Some((name, after_name(rest, &name.label)?)))
                .min_by_key(|(_, left)| left.len());
            if let Some((name, left)) = named {
                stored += &name.key;
                rest = left;
            } else if let Some((key, left)) = by_title(&names, rest)? {
                stored += key;
                rest = left;
            } else if sign.is_ascii_digit() {
                let end = rest
                    .find(|sign: char| !sign.is_ascii_digit() && sign != '.' && sign != ',')
                    .unwrap_or(rest.len());
                stored += &rest[..end].replace(',', ".");
                rest = &rest[end..];
            } else {
                match sign {
                    '+' | '-' | '*' | '/' | '(' | ')' | ' ' => stored.push(sign),
                    '−' | '–' => stored.push('-'),
                    '×' | '·' => stored.push('*'),
                    '÷' | ':' => stored.push('/'),
                    _ => {
                        let word: String = rest
                            .chars()
                            .take_while(|sign| !"+-*/()−×÷".contains(*sign))
                            .collect();
                        return Err(format!("Не нахожу показатель «{}»", word.trim()));
                    }
                }
                rest = &rest[sign.len_utf8()..];
            }
        }
        if stored.trim().is_empty() {
            return Err("Напиши формулу".to_owned());
        }
        Parser::new(&stored, &|_| Some(1.0))
            .run()
            .map_err(str::to_owned)?;
        Ok(stored)
    }

    /// Формула с названиями показателей.
    pub fn show_formula(&self, object: &str, stored: &str) -> String {
        self.formula_names(object)
            .iter()
            .fold(stored.to_owned(), |text, name| {
                text.replace(&name.key, &name.label)
            })
    }

    /// Значение готовой записи. `Null` — не хватает данных или деление на ноль.
    pub fn formula_value(&self, object: &str, stored: &str, kind: MetricKind) -> MetricValue {
        let Some(process) = self.hier.find_object(object) else {
            return MetricValue::Null;
        };
        self.evaluate(process, stored, kind)
    }

    /// Показатель, на который указывает `{result/views}` или `{@028/result/views}` чужого Процесса.
    fn entry_by_key(&self, process: ObjectIx, wanted: &str) -> Option<EntryIx> {
        let inner = wanted.strip_prefix('{')?.strip_suffix('}')?;
        let (process, inner) = match inner.strip_prefix('@') {
            Some(far) => {
                let (object, inner) = far.split_once('/')?;
                (self.hier.find_object(object)?, inner)
            }
            None => (process, inner),
        };
        let (side, id) = inner.split_once('/')?;
        let side = if side == "request" {
            Direction::Request
        } else {
            Direction::Result
        };
        self.process_entries(process, side)
            .into_iter()
            .find(|entry| self.hier.object_metric(*entry).ext_id == id)
    }

    fn evaluate(&self, process: ObjectIx, stored: &str, kind: MetricKind) -> MetricValue {
        let look = |wanted: &str| match self.vals.value[self.entry_by_key(process, wanted)?.idx()] {
            MetricValue::Duration(milliseconds) => Some(milliseconds as f64 / HOUR),
            ref value => value.as_f64(),
        };
        let Some(value) = Parser::new(stored, &look)
            .run()
            .ok()
            .flatten()
            .filter(|value| value.is_finite())
        else {
            return MetricValue::Null;
        };
        let value = readable(value);
        match kind {
            MetricKind::Percentage => MetricValue::Percentage(value),
            MetricKind::Duration => MetricValue::Duration((value * HOUR).round() as i64),
            _ => MetricValue::Number(value),
        }
    }

    /// Пересчитывает все формулы. `true` — хотя бы одно значение изменилось.
    pub(crate) fn recompute_formulas(&mut self) -> bool {
        let formulas: Vec<EntryIx> = self
            .hier
            .live_object_metrics()
            .filter(|entry| !self.hier.object_metric(*entry).formula.is_empty())
            .collect();
        let mut changed = false;
        for entry in formulas {
            let meta = self.hier.object_metric(entry);
            let value = self.evaluate(self.holder(entry), &meta.formula, self.kind_of(entry));
            // Значение Запроса складывает `values`: связь на карте важнее посчитанного.
            let place = if meta.direction == Direction::Request {
                &mut self.vals.given
            } else {
                &mut self.vals.value
            };
            if place[entry.idx()] != value {
                place[entry.idx()] = value;
                changed = true;
            }
        }
        changed
    }

    /// Приведёт ли новая формула показателя обратно к нему же: через формулы или через связи на карте.
    pub(crate) fn formula_loops(&self, entry: EntryIx, stored: &str) -> bool {
        let uses = |entry: EntryIx, formula: &str| -> Vec<EntryIx> {
            let process = self.holder(entry);
            let named = formula
                .split_inclusive('}')
                .filter_map(|part| self.entry_by_key(process, &part[part.find('{')?..]));
            let linked = self
                .hier
                .in_entries(entry)
                .map(|edge| self.hier.edge(edge).from);
            named.chain(linked).collect()
        };
        if stored.trim().is_empty() {
            return false;
        }
        let mut open = uses(entry, stored);
        let mut seen = HashSet::new();
        while let Some(next) = open.pop() {
            if next == entry {
                return true;
            }
            if seen.insert(next) {
                open.extend(uses(next, &self.hier.object_metric(next).formula));
            }
        }
        false
    }

    /// Процесс, которому принадлежит показатель: сам или через его Запрос и Результат.
    fn holder(&self, entry: EntryIx) -> ObjectIx {
        let holder = self.hier.object_metric(entry).object;
        match self.hier.object(holder).kind {
            NodeKind::Container => self.hier.object(holder).parent.unwrap_or(holder),
            _ => holder,
        }
    }

    fn process_entries(&self, process: ObjectIx, side: Direction) -> Vec<EntryIx> {
        let holders =
            std::iter::once(process).chain(self.hier.object(process).children.iter().copied());
        let mut entries: Vec<EntryIx> = Vec::new();
        for holder in holders {
            let object = self.hier.object(holder);
            let inside = object
                .children
                .iter()
                .filter_map(|child| self.hier.object(*child).entry_ix);
            entries.extend(
                inside
                    .chain(object.requests.iter().copied())
                    .chain(object.results.iter().copied()),
            );
        }
        entries.retain(|entry| {
            let meta = self.hier.object_metric(*entry);
            meta.alive && meta.direction == side
        });
        entries.sort_by_key(|entry| entry.0);
        entries.dedup();
        entries
    }

    fn kind_of(&self, entry: EntryIx) -> MetricKind {
        self.hier
            .metric_def(self.hier.object_metric(entry).metric_def)
            .kind
    }
}

/// Какие типы можно считать формулой и брать в неё.
pub fn number_kind(kind: MetricKind) -> bool {
    matches!(
        kind,
        MetricKind::Number | MetricKind::Percentage | MetricKind::Duration
    )
}

/// Две цифры после запятой, а у малых чисел три значащие: 4,29 и 0,000123.
fn readable(value: f64) -> f64 {
    let places = if value == 0.0 {
        2
    } else {
        (2 - value.abs().log10().floor() as i32).clamp(2, 12)
    };
    let scale = 10_f64.powi(places);
    let rounded = (value * scale).round() / scale;
    if rounded.is_finite() {
        rounded
    } else {
        value
    }
}

fn key(direction: Direction, id: &str) -> String {
    let side = if direction == Direction::Request {
        "request"
    } else {
        "result"
    };
    format!("{{{side}/{id}}}")
}

/// Показатель другого Процесса.
fn far_key(object: &str, direction: Direction, id: &str) -> String {
    let near = key(direction, id);
    format!("{{@{object}/{}", &near[1..])
}

fn same_text(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

/// Остаток строки после названия, если строка начинается именно с него.
fn after_name<'a>(text: &'a str, label: &str) -> Option<&'a str> {
    let end = text
        .char_indices()
        .nth(label.chars().count())
        .map_or(text.len(), |(index, _)| index);
    let ends_word =
        !text[end..].starts_with(char::is_alphanumeric) || !label.ends_with(char::is_alphanumeric);
    (same_text(&text[..end], label) && ends_word).then(|| &text[end..])
}

/// Показатель другого Процесса, написанный без его названия. Результат главнее Запроса, который от него зависит.
fn by_title<'a, 'b>(
    names: &'a [FormulaName],
    text: &'b str,
) -> Result<Option<(&'a str, &'b str)>, String> {
    let found: Vec<(&FormulaName, &str)> = names
        .iter()
        .filter_map(|name| Some((name, after_name(text, &name.title)?)))
        .collect();
    let Some(shortest) = found.iter().map(|(_, left)| left.len()).min() else {
        return Ok(None);
    };
    let mut same: Vec<_> = found
        .into_iter()
        .filter(|(_, left)| left.len() == shortest)
        .collect();
    if same
        .iter()
        .any(|(name, _)| name.direction == Direction::Result)
    {
        same.retain(|(name, _)| name.direction == Direction::Result);
    }
    match same.as_slice() {
        [(name, left)] => Ok(Some((&name.key, left))),
        many => {
            let labels: Vec<String> = many
                .iter()
                .map(|(name, _)| format!("«{}»", name.label))
                .collect();
            Err(format!(
                "Таких показателей несколько, уточните: {}",
                labels.join(", ")
            ))
        }
    }
}

struct Parser<'a> {
    rest: &'a str,
    depth: u8,
    look: &'a dyn Fn(&str) -> Option<f64>,
}

const UNFINISHED: &str = "Формула не закончена";

impl<'a> Parser<'a> {
    fn new(text: &'a str, look: &'a dyn Fn(&str) -> Option<f64>) -> Self {
        Self {
            rest: text,
            depth: 0,
            look,
        }
    }

    /// `None` — у одного из показателей ещё нет значения.
    fn run(mut self) -> Result<Option<f64>, &'static str> {
        let value = self.sum()?;
        if self.next().is_some() {
            Err("Между показателями нужен знак")
        } else {
            Ok(value)
        }
    }

    fn next(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }

    fn take(&mut self, signs: &str) -> Option<char> {
        let sign = self.next().filter(|sign| signs.contains(*sign))?;
        self.rest = &self.rest[1..];
        Some(sign)
    }

    fn sum(&mut self) -> Result<Option<f64>, &'static str> {
        let mut left = self.product()?;
        while let Some(sign) = self.take("+-") {
            let right = self.product()?;
            left = left
                .zip(right)
                .map(|(a, b)| if sign == '+' { a + b } else { a - b });
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<Option<f64>, &'static str> {
        let mut left = self.value()?;
        while let Some(sign) = self.take("*/") {
            let right = self.value()?;
            left = left
                .zip(right)
                .map(|(a, b)| if sign == '*' { a * b } else { a / b });
        }
        Ok(left)
    }

    fn value(&mut self) -> Result<Option<f64>, &'static str> {
        if self.depth > 40 {
            return Err("Слишком сложная формула");
        }
        self.depth += 1;
        let value = match self.next() {
            Some('-') => {
                self.take("-");
                self.value()?.map(|value| -value)
            }
            Some('(') => {
                self.take("(");
                let value = self.sum()?;
                self.take(")").ok_or(UNFINISHED)?;
                value
            }
            Some('{') => {
                let end = self.rest.find('}').ok_or(UNFINISHED)? + 1;
                let (key, rest) = self.rest.split_at(end);
                self.rest = rest;
                (self.look)(key)
            }
            Some(sign) if sign.is_ascii_digit() => {
                let end = self
                    .rest
                    .find(|sign: char| !sign.is_ascii_digit() && sign != '.')
                    .unwrap_or(self.rest.len());
                let (number, rest) = self.rest.split_at(end);
                self.rest = rest;
                Some(number.parse().map_err(|_| "Проверь число")?)
            }
            Some(')') | None => return Err(UNFINISHED),
            Some(_) => return Err("Лишний знак в формуле"),
        };
        self.depth -= 1;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{command::Command, types::Scope};

    fn engine() -> Engine {
        let mut engine = Engine::new();
        let mut commands = vec![Command::AddObject {
            id: Some("1".to_owned()),
            name: "YouTube".to_owned(),
            kind: NodeKind::Process,
            author: None,
            at: None,
            parent: None,
            direction: None,
            icon: None,
            description: None,
        }];
        for (id, name, kind, dir, value) in [
            (
                "views",
                "Просмотры",
                MetricKind::Number,
                Direction::Result,
                MetricValue::Number(980.0),
            ),
            (
                "views7",
                "Просмотры за 7 дней",
                MetricKind::Number,
                Direction::Result,
                MetricValue::Number(70.0),
            ),
            (
                "comments",
                "Комментарии",
                MetricKind::Number,
                Direction::Result,
                MetricValue::Number(49.0),
            ),
            (
                "time",
                "Время",
                MetricKind::Duration,
                Direction::Result,
                MetricValue::Duration(5_400_000),
            ),
            (
                "rate",
                "Отклик",
                MetricKind::Percentage,
                Direction::Result,
                MetricValue::Null,
            ),
            (
                "views",
                "Просмотры",
                MetricKind::Number,
                Direction::Request,
                MetricValue::Null,
            ),
        ] {
            let definition = format!("{id}{dir:?}");
            commands.push(Command::AddMetricDef {
                id: Some(definition.clone()),
                name: name.to_owned(),
                kind,
                unit: String::new(),
                api: None,
            });
            commands.push(Command::AddMetricEntry {
                object: "1".to_owned(),
                dir,
                id: Some(id.to_owned()),
                metric_def: definition,
                name: name.to_owned(),
                value,
                required: MetricValue::Null,
                max: None,
                fact: MetricValue::Null,
            });
        }
        engine.apply_batch(Scope::Root, commands).unwrap();
        engine
    }

    fn set(engine: &mut Engine, entry: &str, text: &str) -> Result<(), String> {
        let formula = if text.is_empty() {
            String::new()
        } else {
            engine.read_formula("1", text)?
        };
        engine
            .apply(
                Scope::Root,
                Command::SetFormula {
                    object: "1".to_owned(),
                    entry: entry.to_owned(),
                    formula,
                    direction: Direction::Result,
                },
            )
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn value(engine: &Engine, entry: &str) -> MetricValue {
        let (_, entry) = engine
            .find_entry_in_direction("1", entry, Direction::Result)
            .unwrap();
        engine.values().value[entry.idx()].clone()
    }

    #[test]
    fn a_formula_follows_its_metrics() {
        let mut engine = engine();
        set(&mut engine, "rate", "= комментарии / Просмотры × 100").unwrap();
        assert_eq!(value(&engine, "rate"), MetricValue::Percentage(5.0));
        engine
            .apply_batch(
                Scope::Root,
                vec![
                    Command::SetValue {
                        object: "1".to_owned(),
                        entry: "views".to_owned(),
                        value: MetricValue::Number(490.0),
                    },
                    Command::RenameMetricEntry {
                        object: "1".to_owned(),
                        entry: "comments".to_owned(),
                        name: "Ответы".to_owned(),
                    },
                ],
            )
            .unwrap();
        assert_eq!(value(&engine, "rate"), MetricValue::Percentage(10.0));
        let (_, entry) = engine
            .find_entry_in_direction("1", "rate", Direction::Result)
            .unwrap();
        let stored = engine.hierarchy().object_metric(entry).formula.clone();
        assert_eq!(
            engine.show_formula("1", &stored),
            "Ответы / Просмотры * 100"
        );
        // Записанное поверх формулы значение она пересчитывает; журнал хранит саму формулу.
        engine
            .apply(
                Scope::Root,
                Command::SetValue {
                    object: "1".to_owned(),
                    entry: "rate".to_owned(),
                    value: MetricValue::Percentage(1.0),
                },
            )
            .unwrap();
        assert_eq!(value(&engine, "rate"), MetricValue::Percentage(10.0));
        let mut again = Engine::from_command_journal(engine.command_journal().to_vec()).unwrap();
        assert_eq!(value(&again, "rate"), MetricValue::Percentage(10.0));
        set(&mut again, "rate", "").unwrap();
        assert_eq!(
            value(&again, "rate"),
            MetricValue::Percentage(10.0),
            "без формулы остаётся последнее значение"
        );
    }

    #[test]
    fn names_numbers_and_mistakes_are_read_like_a_person_writes_them() {
        let mut engine = engine();
        for (text, wanted) in [
            ("Просмотры за 7 дней / 7", 10.0),
            ("-(2 + 3) * 2,5", -12.5),
            ("Просмотры - Просмотры (Запрос)", 980.0),
            ("Время * 2", 3.0),
            ("Комментарии / 11", 4.45),
            ("1 / 7000", 0.000143),
        ] {
            let stored = engine.read_formula("1", text).unwrap();
            assert_eq!(
                engine.formula_value("1", &stored, MetricKind::Number),
                MetricValue::Number(wanted),
                "{text}"
            );
        }
        for text in [
            "",
            "Просмотры /",
            "Просмотры Комментарии",
            "Продажи * 2",
            "(1 + 2",
            "1.2.3",
        ] {
            assert!(engine.read_formula("1", text).is_err(), "{text}");
        }
        let zero = engine.read_formula("1", "1 / (Просмотры - 980)").unwrap();
        assert_eq!(
            engine.formula_value("1", &zero, MetricKind::Number),
            MetricValue::Null
        );

        set(&mut engine, "comments", "Просмотры * 2").unwrap();
        assert!(set(&mut engine, "comments", "Комментарии + 1").is_err());
        assert!(
            set(&mut engine, "views", "Комментарии / 2").is_err(),
            "формулы не ходят по кругу"
        );
    }

    fn add(engine: &mut Engine, object: &str, name: &str, dir: Direction, value: f64) {
        let known = engine.hier.find_object(object).is_some();
        let process = Command::AddObject {
            id: Some(object.to_owned()),
            name: format!("Процесс {object}"),
            kind: NodeKind::Process,
            author: None,
            at: None,
            parent: None,
            direction: None,
            icon: None,
            description: None,
        };
        let definition = format!("{object}{name}{dir:?}");
        let mut commands = if known { Vec::new() } else { vec![process] };
        commands.push(Command::AddMetricDef {
            id: Some(definition.clone()),
            name: name.to_owned(),
            kind: MetricKind::Number,
            unit: String::new(),
            api: None,
        });
        commands.push(Command::AddMetricEntry {
            object: object.to_owned(),
            dir,
            id: Some(name.to_owned()),
            metric_def: definition,
            name: name.to_owned(),
            value: MetricValue::Number(value),
            required: MetricValue::Null,
            max: None,
            fact: MetricValue::Null,
        });
        engine.apply_batch(Scope::Root, commands).unwrap();
    }

    /// Баланс карты в гривнах, курс в другом процессе, а Запрос бюджета — в долларах.
    #[test]
    fn a_request_counts_a_balance_in_dollars_from_other_processes() {
        let mut engine = Engine::new();
        add(
            &mut engine,
            "061",
            "Баланс карты",
            Direction::Result,
            43_000.0,
        );
        add(&mut engine, "062", "Курс доллара", Direction::Result, 43.0);
        add(&mut engine, "028", "Бюджет", Direction::Request, 0.0);
        let formula = engine
            .read_formula(
                "028",
                "Баланс карты (Процесс 061) / Курс доллара (Процесс 062)",
            )
            .unwrap();
        assert_eq!(
            formula,
            "{@061/result/Баланс карты} / {@062/result/Курс доллара}"
        );
        assert_eq!(
            engine
                .read_formula("028", "Баланс карты / Курс доллара")
                .unwrap(),
            formula,
            "единственный показатель узнаётся и без процесса"
        );
        let set = |engine: &mut Engine, object: &str, entry: &str, formula: &str, direction| {
            engine.apply(
                Scope::Root,
                Command::SetFormula {
                    object: object.to_owned(),
                    entry: entry.to_owned(),
                    formula: formula.to_owned(),
                    direction,
                },
            )
        };
        let budget = |engine: &Engine| {
            engine.values().value[engine
                .find_entry_in_direction("028", "Бюджет", Direction::Request)
                .unwrap()
                .1
                .idx()]
            .clone()
        };
        set(&mut engine, "028", "Бюджет", &formula, Direction::Request).unwrap();
        assert_eq!(budget(&engine), MetricValue::Number(1000.0));
        engine
            .apply(
                Scope::Root,
                Command::SetValue {
                    object: "061".to_owned(),
                    entry: "Баланс карты".to_owned(),
                    value: MetricValue::Number(86_000.0),
                },
            )
            .unwrap();
        assert_eq!(budget(&engine), MetricValue::Number(2000.0));
        assert_eq!(
            engine.show_formula("028", &formula),
            "Баланс карты (Процесс 061) / Курс доллара (Процесс 062)"
        );
        let mut again = Engine::from_command_journal(engine.command_journal().to_vec()).unwrap();
        assert_eq!(budget(&again), MetricValue::Number(2000.0));

        assert!(
            set(
                &mut again,
                "061",
                "Баланс карты",
                "{@028/request/Бюджет} * 2",
                Direction::Result
            )
            .is_err(),
            "круг через другой процесс"
        );
        set(&mut again, "028", "Бюджет", "", Direction::Request).unwrap();
        assert_eq!(budget(&again), MetricValue::Number(0.0));
        let written = serde_json::to_string(&Command::SetFormula {
            object: "1".to_owned(),
            entry: "a".to_owned(),
            formula: "1".to_owned(),
            direction: Direction::Result,
        })
        .unwrap();
        assert!(
            !written.contains("direction"),
            "прежние журналы не меняются"
        );
        let old: Command = serde_json::from_str(&written).unwrap();
        assert!(matches!(
            old,
            Command::SetFormula {
                direction: Direction::Result,
                ..
            }
        ));
    }

    /// В эфире «Релиз» был создан текстом: норма 5 не показывалась, а сменить тип было нечем.
    #[test]
    fn a_text_metric_shows_its_goal_and_becomes_a_number() {
        let mut engine = Engine::new();
        add(&mut engine, "028", "Релиз", Direction::Result, 0.0);
        add(&mut engine, "580", "Релиз", Direction::Request, 0.0);
        let kind = |engine: &mut Engine, kind| {
            engine
                .apply(
                    Scope::Root,
                    Command::SetMetricDefKind {
                        metric_def: "028РелизResult".to_owned(),
                        kind,
                    },
                )
                .unwrap()
        };
        engine
            .apply(
                Scope::Root,
                Command::Connect {
                    from_object: "028".to_owned(),
                    from_entry: "Релиз".to_owned(),
                    to_object: "580".to_owned(),
                    to_entry: "Релиз".to_owned(),
                    throughput: 100.0,
                },
            )
            .unwrap();
        kind(&mut engine, MetricKind::Text);
        let text = |text: &str| MetricValue::Text(text.to_owned());
        engine
            .apply_batch(
                Scope::Root,
                vec![
                    Command::SetValue {
                        object: "028".to_owned(),
                        entry: "Релиз".to_owned(),
                        value: text("1"),
                    },
                    Command::SetRequired {
                        object: "580".to_owned(),
                        entry: "Релиз".to_owned(),
                        required: text("5 шт."),
                    },
                ],
            )
            .unwrap();
        let place = engine
            .find_entry_in_direction("028", "Релиз", Direction::Result)
            .unwrap()
            .1
            .idx();
        assert_eq!(
            (
                &engine.values().value[place],
                &engine.values().required[place]
            ),
            (&text("1"), &text("5 шт."))
        );
        kind(&mut engine, MetricKind::Number);
        assert_eq!(
            (
                &engine.values().value[place],
                &engine.values().required[place]
            ),
            (&MetricValue::Number(1.0), &MetricValue::Number(5.0))
        );
        let request = engine
            .find_entry_in_direction("580", "Релиз", Direction::Request)
            .unwrap()
            .1;
        assert_eq!(
            engine.kind_of(request),
            MetricKind::Number,
            "связанный показатель меняет тип вместе с ним"
        );
    }
}

//! Формула показателя: значение, которое Polygram считает из соседних показателей Процесса.
//!
//! В карте хранится запись со стабильными ID — `{result/views} / {request/budget} * 100`,
//! поэтому переименование показателя формулу не ломает. Человек видит и пишет названия.

use crate::{
    engine::Engine,
    types::{Direction, EntryIx, MetricKind, MetricValue, NodeKind},
};

const HOUR: f64 = 3_600_000.0;

/// Показатель, который можно взять в формулу.
#[derive(Clone, Debug, PartialEq)]
pub struct FormulaName {
    pub label: String,
    pub entry: EntryIx,
    key: String,
}

impl Engine {
    /// Числовые показатели Процесса. Одинаковые названия различает сторона.
    pub fn formula_names(&self, object: &str) -> Vec<FormulaName> {
        let Some(process) = self.hier.find_object(object) else { return Vec::new() };
        let entries: Vec<EntryIx> = [Direction::Result, Direction::Request]
            .into_iter()
            .flat_map(|side| self.process_entries(process, side))
            .filter(|entry| number_kind(self.kind_of(*entry)))
            .collect();
        let mut names: Vec<FormulaName> = Vec::new();
        for entry in entries {
            let meta = self.hier.object_metric(entry);
            let title = self.title_of(entry);
            let taken = |label: &str| names.iter().any(|name| same_text(&name.label, label));
            let label = match meta.direction {
                Direction::Request if taken(&title) => format!("{title} (Запрос)"),
                _ => title,
            };
            if !taken(&label) && !label.trim().is_empty() {
                names.push(FormulaName { label, entry, key: key(meta.direction, &meta.ext_id) });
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
            } else if sign.is_ascii_digit() {
                let end = rest.find(|sign: char| !sign.is_ascii_digit() && sign != '.' && sign != ',').unwrap_or(rest.len());
                stored += &rest[..end].replace(',', ".");
                rest = &rest[end..];
            } else {
                match sign {
                    '+' | '-' | '*' | '/' | '(' | ')' | ' ' => stored.push(sign),
                    '−' | '–' => stored.push('-'),
                    '×' | '·' => stored.push('*'),
                    '÷' | ':' => stored.push('/'),
                    _ => {
                        let word: String = rest.chars().take_while(|sign| !"+-*/()−×÷".contains(*sign)).collect();
                        return Err(format!("Не нахожу показатель «{}»", word.trim()));
                    }
                }
                rest = &rest[sign.len_utf8()..];
            }
        }
        if stored.trim().is_empty() {
            return Err("Напиши формулу".to_owned());
        }
        Parser::new(&stored, &|_| Some(1.0)).run().map_err(str::to_owned)?;
        Ok(stored)
    }

    /// Формула с названиями показателей.
    pub fn show_formula(&self, object: &str, stored: &str) -> String {
        self.formula_names(object).iter().fold(stored.to_owned(), |text, name| text.replace(&name.key, &name.label))
    }

    /// Значение готовой записи. `Null` — не хватает данных или деление на ноль.
    pub fn formula_value(&self, object: &str, stored: &str, kind: MetricKind) -> MetricValue {
        let Some(process) = self.hier.find_object(object) else { return MetricValue::Null };
        let entries: Vec<EntryIx> =
            [Direction::Result, Direction::Request].into_iter().flat_map(|side| self.process_entries(process, side)).collect();
        self.evaluate(&entries, stored, kind)
    }

    fn evaluate(&self, entries: &[EntryIx], stored: &str, kind: MetricKind) -> MetricValue {
        let look = |wanted: &str| {
            let entry = entries.iter().find(|entry| {
                let meta = self.hier.object_metric(**entry);
                meta.alive && key(meta.direction, &meta.ext_id) == wanted
            })?;
            match self.vals.value[entry.idx()] {
                MetricValue::Duration(milliseconds) => Some(milliseconds as f64 / HOUR),
                ref value => value.as_f64(),
            }
        };
        let Some(value) = Parser::new(stored, &look).run().ok().flatten().filter(|value| value.is_finite()) else {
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
        let formulas: Vec<EntryIx> =
            self.hier.live_object_metrics().filter(|entry| !self.hier.object_metric(*entry).formula.is_empty()).collect();
        let mut changed = false;
        for entry in formulas {
            let entries = self.neighbours(entry);
            let value = self.evaluate(&entries, &self.hier.object_metric(entry).formula, self.kind_of(entry));
            if self.vals.value[entry.idx()] != value {
                self.vals.value[entry.idx()] = value;
                changed = true;
            }
        }
        changed
    }

    /// Приведёт ли новая формула показателя обратно к нему же через формулы этого Процесса.
    pub(crate) fn formula_loops(&self, entry: EntryIx, stored: &str) -> bool {
        let entries = self.neighbours(entry);
        let uses = |formula: &str| -> Vec<EntryIx> {
            entries
                .iter()
                .filter(|other| {
                    let meta = self.hier.object_metric(**other);
                    formula.contains(&key(meta.direction, &meta.ext_id))
                })
                .copied()
                .collect()
        };
        let mut open = uses(stored);
        let mut seen = Vec::new();
        while let Some(next) = open.pop() {
            if next == entry {
                return true;
            }
            if !seen.contains(&next) {
                seen.push(next);
                open.extend(uses(&self.hier.object_metric(next).formula));
            }
        }
        false
    }

    fn neighbours(&self, entry: EntryIx) -> Vec<EntryIx> {
        let holder = self.hier.object_metric(entry).object;
        let process = match self.hier.object(holder).kind {
            NodeKind::Container => self.hier.object(holder).parent.unwrap_or(holder),
            _ => holder,
        };
        [Direction::Result, Direction::Request].into_iter().flat_map(|side| self.process_entries(process, side)).collect()
    }

    fn process_entries(&self, process: crate::types::ObjectIx, side: Direction) -> Vec<EntryIx> {
        let holders = std::iter::once(process).chain(self.hier.object(process).children.iter().copied());
        let mut entries: Vec<EntryIx> = Vec::new();
        for holder in holders {
            let object = self.hier.object(holder);
            let inside = object.children.iter().filter_map(|child| self.hier.object(*child).entry_ix);
            entries.extend(inside.chain(object.requests.iter().copied()).chain(object.results.iter().copied()));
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
        self.hier.metric_def(self.hier.object_metric(entry).metric_def).kind
    }

    fn title_of(&self, entry: EntryIx) -> String {
        self.hier
            .objects
            .iter()
            .find(|object| object.alive && object.entry_ix == Some(entry))
            .map_or_else(|| self.hier.metric_def(self.hier.object_metric(entry).metric_def).name.clone(), |object| object.name.clone())
    }
}

/// Какие типы можно считать формулой и брать в неё.
pub fn number_kind(kind: MetricKind) -> bool {
    matches!(kind, MetricKind::Number | MetricKind::Percentage | MetricKind::Duration)
}

/// Две цифры после запятой, а у малых чисел три значащие: 4,29 и 0,000123.
fn readable(value: f64) -> f64 {
    let places = if value == 0.0 { 2 } else { (2 - value.abs().log10().floor() as i32).clamp(2, 12) };
    let scale = 10_f64.powi(places);
    let rounded = (value * scale).round() / scale;
    if rounded.is_finite() { rounded } else { value }
}

fn key(direction: Direction, id: &str) -> String {
    let side = if direction == Direction::Request { "request" } else { "result" };
    format!("{{{side}/{id}}}")
}

fn same_text(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

/// Остаток строки после названия, если строка начинается именно с него.
fn after_name<'a>(text: &'a str, label: &str) -> Option<&'a str> {
    let end = text.char_indices().nth(label.chars().count()).map_or(text.len(), |(index, _)| index);
    let ends_word = !text[end..].starts_with(char::is_alphanumeric) || !label.ends_with(char::is_alphanumeric);
    (same_text(&text[..end], label) && ends_word).then(|| &text[end..])
}

struct Parser<'a> {
    rest: &'a str,
    depth: u8,
    look: &'a dyn Fn(&str) -> Option<f64>,
}

const UNFINISHED: &str = "Формула не закончена";

impl<'a> Parser<'a> {
    fn new(text: &'a str, look: &'a dyn Fn(&str) -> Option<f64>) -> Self {
        Self { rest: text, depth: 0, look }
    }

    /// `None` — у одного из показателей ещё нет значения.
    fn run(mut self) -> Result<Option<f64>, &'static str> {
        let value = self.sum()?;
        if self.next().is_some() { Err("Между показателями нужен знак") } else { Ok(value) }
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
            left = left.zip(right).map(|(a, b)| if sign == '+' { a + b } else { a - b });
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<Option<f64>, &'static str> {
        let mut left = self.value()?;
        while let Some(sign) = self.take("*/") {
            let right = self.value()?;
            left = left.zip(right).map(|(a, b)| if sign == '*' { a * b } else { a / b });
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
                let end = self.rest.find(|sign: char| !sign.is_ascii_digit() && sign != '.').unwrap_or(self.rest.len());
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
            ("views", "Просмотры", MetricKind::Number, Direction::Result, MetricValue::Number(980.0)),
            ("views7", "Просмотры за 7 дней", MetricKind::Number, Direction::Result, MetricValue::Number(70.0)),
            ("comments", "Комментарии", MetricKind::Number, Direction::Result, MetricValue::Number(49.0)),
            ("time", "Время", MetricKind::Duration, Direction::Result, MetricValue::Duration(5_400_000)),
            ("rate", "Отклик", MetricKind::Percentage, Direction::Result, MetricValue::Null),
            ("views", "Просмотры", MetricKind::Number, Direction::Request, MetricValue::Null),
        ] {
            let definition = format!("{id}{dir:?}");
            commands.push(Command::AddMetricDef { id: Some(definition.clone()), name: name.to_owned(), kind, unit: String::new(), api: None });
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
        let formula = if text.is_empty() { String::new() } else { engine.read_formula("1", text)? };
        engine
            .apply(Scope::Root, Command::SetFormula { object: "1".to_owned(), entry: entry.to_owned(), formula })
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn value(engine: &Engine, entry: &str) -> MetricValue {
        let (_, entry) = engine.find_entry_in_direction("1", entry, Direction::Result).unwrap();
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
                    Command::SetValue { object: "1".to_owned(), entry: "views".to_owned(), value: MetricValue::Number(490.0) },
                    Command::RenameMetricEntry { object: "1".to_owned(), entry: "comments".to_owned(), name: "Ответы".to_owned() },
                ],
            )
            .unwrap();
        assert_eq!(value(&engine, "rate"), MetricValue::Percentage(10.0));
        let (_, entry) = engine.find_entry_in_direction("1", "rate", Direction::Result).unwrap();
        let stored = engine.hierarchy().object_metric(entry).formula.clone();
        assert_eq!(engine.show_formula("1", &stored), "Ответы / Просмотры * 100");
        // Записанное поверх формулы значение она пересчитывает; журнал хранит саму формулу.
        engine.apply(Scope::Root, Command::SetValue { object: "1".to_owned(), entry: "rate".to_owned(), value: MetricValue::Percentage(1.0) }).unwrap();
        assert_eq!(value(&engine, "rate"), MetricValue::Percentage(10.0));
        let mut again = Engine::from_command_journal(engine.command_journal().to_vec()).unwrap();
        assert_eq!(value(&again, "rate"), MetricValue::Percentage(10.0));
        set(&mut again, "rate", "").unwrap();
        assert_eq!(value(&again, "rate"), MetricValue::Percentage(10.0), "без формулы остаётся последнее значение");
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
            assert_eq!(engine.formula_value("1", &stored, MetricKind::Number), MetricValue::Number(wanted), "{text}");
        }
        for text in ["", "Просмотры /", "Просмотры Комментарии", "Продажи * 2", "(1 + 2", "1.2.3"] {
            assert!(engine.read_formula("1", text).is_err(), "{text}");
        }
        let zero = engine.read_formula("1", "1 / (Просмотры - 980)").unwrap();
        assert_eq!(engine.formula_value("1", &zero, MetricKind::Number), MetricValue::Null);

        set(&mut engine, "comments", "Просмотры * 2").unwrap();
        assert!(set(&mut engine, "comments", "Комментарии + 1").is_err());
        assert!(set(&mut engine, "views", "Комментарии / 2").is_err(), "формулы не ходят по кругу");
    }
}

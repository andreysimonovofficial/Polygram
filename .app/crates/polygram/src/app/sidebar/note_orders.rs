//! Поручения в заметке: строка с отметкой отдела, процесса или показателя.
//!
//! До передачи отметка записана как `[@Имя](polygram:370)`, после неё — `[@Имя](polygram:370/todo_1)`.

use std::ops::Range;

use super::{
    catalog::{plain_name, Catalog, TargetKind},
    note_text::{self, Line, Role, MENTION},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Order {
    /// Отметка целиком, вместе со скрытыми знаками.
    pub range: Range<usize>,
    /// Номер отмеченного узла или показателя.
    pub mark: String,
    /// Задача, которой поручение стало после передачи.
    pub todo: Option<String>,
    pub text: String,
}

/// Отметка, как она записана в файле заметки.
pub fn mark(id: &str, name: &str) -> String {
    format!("[@{}]({MENTION}{id})", plain_name(name))
}

fn mentions(line: &Line) -> impl Iterator<Item = (Range<usize>, &str)> {
    let targets = line.pieces.iter().filter_map(|piece| if let Role::Mention(id) = &piece.role { Some(id.as_str()) } else { None });
    note_text::atoms(line).into_iter().zip(targets)
}

/// Видимый текст строки без знаков разметки и без отметки `except`.
fn visible(text: &str, line: &Line, except: &Range<usize>) -> String {
    let shown = line.pieces.iter().filter(|piece| matches!(piece.role, Role::Text | Role::Link(_) | Role::Mention(_)));
    let shown = shown.filter(|piece| !(except.start <= piece.range.start && piece.range.end <= except.end));
    shown.map(|piece| text[piece.range.clone()].trim_start_matches(if matches!(piece.role, Role::Mention(_)) { "@" } else { "" })).collect()
}

/// Поручение начинается с дела: знаки и предлог, оставшиеся от отметки, убираются.
fn clean(text: &str) -> String {
    let words: Vec<&str> = text.trim_start_matches(|sign: char| sign.is_whitespace() || ",.:;-—".contains(sign)).split_whitespace().collect();
    words.join(" ").replace(" ,", ",").trim_end_matches([',', ':', ' ']).to_owned()
}

fn capital(text: &str) -> String {
    let mut signs = text.chars();
    signs.next().map(|first| first.to_uppercase().chain(signs).collect()).unwrap_or_default()
}

pub fn orders(text: &str, catalog: &Catalog) -> Vec<Order> {
    if !text.contains(MENTION) {
        return Vec::new();
    }
    let mut orders = Vec::new();
    for line in note_text::parse(text) {
        let known: Vec<_> = mentions(&line).filter_map(|(range, id)| Some((range, id, catalog.get(id)?))).collect();
        let to_node = known.iter().any(|(_, _, target)| target.kind != TargetKind::Metric);
        for (range, id, target) in known {
            // «@Маркетинг довести @Скачивания до 100»: исполнитель назван, показатель только уточняет.
            if to_node && target.kind == TargetKind::Metric {
                continue;
            }
            let own = clean(&visible(text, &line, &range));
            let own = if target.kind == TargetKind::Metric && !own.is_empty() { format!("{}: {own}", target.name) } else { capital(&own) };
            let (mark, todo) = id.split_once('/').map_or((id, None), |(mark, todo)| (mark, Some(todo.to_owned())));
            orders.push(Order { range, mark: mark.to_owned(), todo, text: own });
        }
    }
    orders
}

/// Записывает в отметку номер задачи.
pub fn bind(text: &mut String, order: &Order, name: &str, todo: &str) {
    text.replace_range(order.range.clone(), &mark(&format!("{}/{todo}", order.mark), name));
}

/// Кого отмечает заметка.
pub fn marked(text: &str) -> Vec<String> {
    if !text.contains(MENTION) {
        return Vec::new();
    }
    let lines = note_text::parse(text);
    let mut found: Vec<String> = lines.iter().flat_map(|line| mentions(line).map(|(_, id)| id.split('/').next().unwrap_or(id).to_owned())).collect();
    found.sort();
    found.dedup();
    found
}

/// Меняет имя в отметках узла. `None` — менять нечего.
pub fn rename(text: &str, id: &str, name: &str) -> Option<String> {
    let mut new = text.to_owned();
    for line in note_text::parse(text).iter().rev() {
        let found: Vec<_> = mentions(line).filter(|(_, mark)| mark.split('/').next() == Some(id)).collect();
        for (range, full) in found.into_iter().rev() {
            new.replace_range(range, &mark(full, name));
        }
    }
    (new != text).then_some(new)
}

/// Текст для чтения вне редактора: без разметки, отметки названы.
pub fn plain(text: &str) -> String {
    let lines = note_text::parse(text);
    lines.iter().map(|line| visible(text, line, &(usize::MAX..usize::MAX)).trim().to_owned()).collect::<Vec<_>>().join("\n")
}

/// Первая непустая строка: так называется заметка, которой не дали названия.
pub fn first_line(text: &str) -> Option<String> {
    let mut left = text;
    while !left.is_empty() {
        let (line, rest) = left.split_once('\n').unwrap_or((left, ""));
        let shown = plain(line);
        if !shown.is_empty() {
            return Some(shown.chars().take(80).collect::<String>().trim().to_owned());
        }
        left = rest;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sidebar::catalog::{Catalog, Target};
    use egui_lucide::Lucide;

    fn catalog() -> Catalog {
        let target = |id: &str, name: &str, kind, makers: &[&str]| Target {
            id: id.to_owned(), name: name.to_owned(), kind, icon: Lucide::Gauge, makers: makers.iter().map(|id| (*id).to_owned()).collect(), users: Vec::new(),
        };
        Catalog::of(vec![
            target("370", "Маркетинг", TargetKind::Department, &[]),
            target("504", "Сайт", TargetKind::Process, &[]),
            target("485", "Скачивания", TargetKind::Metric, &["504"]),
        ])
    }

    #[test]
    fn a_marked_line_is_an_order_and_the_rest_stays_a_thought() {
        let catalog = catalog();
        let text = "Мысль\n- [@Маркетинг](polygram:370) сделать **баннер**\n[@Скачивания](polygram:485) довести до 100\n\
            [@Маркетинг](polygram:370/todo_7), поднять [@Скачивания](polygram:485)\n[@Удалён](polygram:999) нет";
        let found = orders(text, &catalog);
        let seen: Vec<_> = found.iter().map(|order| (order.mark.as_str(), order.todo.as_deref(), order.text.as_str())).collect();
        assert_eq!(seen, [
            ("370", None, "Сделать баннер"),
            ("485", None, "Скачивания: довести до 100"),
            ("370", Some("todo_7"), "Поднять Скачивания"),
        ]);
        assert_eq!(marked(text), ["370", "485", "999"]);

        let mut sent = text.to_owned();
        bind(&mut sent, &found[0], "Маркетинг", "todo_1");
        assert_eq!(orders(&sent, &catalog)[0].todo.as_deref(), Some("todo_1"));
        let renamed = rename(&sent, "370", "PR [новый]").unwrap();
        assert!(renamed.contains("[@PR (новый)](polygram:370/todo_1) сделать") && renamed.contains("(polygram:370/todo_7)"), "{renamed}");
        assert!(rename(&renamed, "370", "PR [новый]").is_none());
        assert_eq!(first_line("\n## \n- [ ] [@Сайт](polygram:504) дело").as_deref(), Some("Сайт дело"));
    }
}

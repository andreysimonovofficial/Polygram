//! Отметки отделов, процессов и показателей в тексте заметки: `[@Имя](polygram:370)`.
//!
//! В прежних заметках после номера бывает номер задачи: `polygram:370/todo_1`. Он ни на что не влияет.

use std::ops::Range;

use super::{
    catalog::plain_name,
    note_text::{self, Line, Role, MENTION},
};

/// Отметка, как она записана в файле заметки.
pub fn mark(id: &str, name: &str) -> String {
    format!("[@{}]({MENTION}{id})", plain_name(name))
}

fn mentions(line: &Line) -> impl Iterator<Item = (Range<usize>, &str)> {
    let targets = line.pieces.iter().filter_map(|piece| if let Role::Mention(id) = &piece.role { Some(id.as_str()) } else { None });
    note_text::atoms(line).into_iter().zip(targets)
}

/// Видимый текст строки без знаков разметки.
fn visible(text: &str, line: &Line) -> String {
    let shown = line.pieces.iter().filter(|piece| matches!(piece.role, Role::Text | Role::Link(_) | Role::Mention(_)));
    shown.map(|piece| text[piece.range.clone()].trim_start_matches(if matches!(piece.role, Role::Mention(_)) { "@" } else { "" })).collect()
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
    lines.iter().map(|line| visible(text, line).trim().to_owned()).collect::<Vec<_>>().join("\n")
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

    #[test]
    fn marks_are_found_and_renamed_even_with_an_old_task() {
        let text = "Мысль\n- [@Маркетинг](polygram:370) сделать **баннер**\n[@Скачивания](polygram:485) довести до 100\n\
            [@Маркетинг](polygram:370/todo_7), поднять [@Скачивания](polygram:485)\n[@Удалён](polygram:999) нет";
        assert_eq!(marked(text), ["370", "485", "999"]);
        let renamed = rename(text, "370", "PR [новый]").unwrap();
        assert!(renamed.contains("[@PR (новый)](polygram:370) сделать") && renamed.contains("[@PR (новый)](polygram:370/todo_7), поднять"), "{renamed}");
        assert!(rename(&renamed, "370", "PR [новый]").is_none());
        assert_eq!(first_line("\n## \n- [ ] [@Сайт](polygram:504) дело").as_deref(), Some("Сайт дело"));
    }
}

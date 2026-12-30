//! Что изменилось в состоянии узла с прошлого сообщения.

use crate::app::shared_map;

/// Новое для агента и отпечатки всех разделов. `None` — ничего не изменилось.
///
/// Прежнее состояние уже есть в разговоре. Целиком оно повторяется, только если раздел исчез:
/// по отпечатку не назвать, какой.
pub(super) fn news(state: &str, seen: &str) -> (Option<String>, String) {
    let parts = sections(state);
    let marks: Vec<String> = parts
        .iter()
        .map(|part| shared_map::hash(&part.as_str().into())[..16].to_owned())
        .collect();
    let known: Vec<&str> = seen.split(' ').filter(|mark| !mark.is_empty()).collect();
    let fresh: Vec<&str> = parts
        .iter()
        .zip(&marks)
        .filter(|(_, mark)| !known.contains(&mark.as_str()))
        .map(|(part, _)| part.as_str())
        .collect();
    let news = if fresh.is_empty() && known.len() == marks.len() {
        None
    } else if fresh.len() == parts.len() || known.len() > marks.len() || fresh.is_empty() {
        Some(state.to_owned())
    } else {
        Some(format!("СОСТОЯНИЕ УЗЛА ИЗМЕНИЛОСЬ (его сообщает Polygram). Эти разделы заменяют прежние, остальные верны:\n\n{}", fresh.join("\n\n")))
    };
    (news, marks.join(" "))
}

/// Раздел начинается со строки заглавными буквами и двоеточия. Пустая строка внутри раздела его не делит.
fn sections(state: &str) -> Vec<String> {
    let mut sections: Vec<String> = Vec::new();
    for part in state.split("\n\n") {
        let title = part.trim_start().lines().next().unwrap_or_default();
        let starts = title.ends_with(':') && title.chars().take(4).all(char::is_uppercase);
        match sections.last_mut() {
            Some(last) if !starts => {
                last.push_str("\n\n");
                last.push_str(part);
            }
            _ => sections.push(part.trim_end().to_owned()),
        }
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_sections_are_repeated() {
        let state = |fact: u32, work: &str| {
            format!("СОСТОЯНИЕ УЗЛА СЕЙЧАС (его сообщает Polygram).\n\nПОКАЗАТЕЛИ ЗАПРОСА:\n- Ролики: есть {fact}\n\nОТКРЫТЫЕ ЗАДАЧИ To-Do:\n- Снять\n\nс пустой строкой\n{work}")
        };
        let (first, seen) = news(&state(1, ""), "");
        assert_eq!(first.as_deref(), Some(state(1, "").as_str()));
        assert_eq!(news(&state(1, ""), &seen), (None, seen.clone()));

        let (changed, next) = news(&state(2, ""), &seen);
        let changed = changed.unwrap();
        assert!(
            changed.contains("есть 2") && !changed.contains("Снять"),
            "{changed}"
        );

        let works = "\nПОСЛЕДНИЕ РАБОТЫ ЭТОГО УЗЛА, НОВЫЕ СВЕРХУ:\n- Ролик готов";
        let (added, last) = news(&state(2, works), &next);
        assert!(added.unwrap().ends_with("- Ролик готов"));
        // Раздел исчез или сессию вела прежняя версия: состояние повторяется целиком.
        assert_eq!(news(&state(2, ""), &last).0, Some(state(2, "")));
        assert_eq!(news(&state(2, ""), &"a".repeat(64)).0, Some(state(2, "")));
    }
}

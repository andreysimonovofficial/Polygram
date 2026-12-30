//! Что делает инструмент внешнего сервиса. Одно правило и для проверки шага, и для окна «Инструменты».

/// Действие внешнего сервиса только читает: так начинается его название и ничего опасного в нём нет.
pub fn reads(action: &str) -> bool {
    const READS: [&str; 9] = [
        "get", "list", "search", "read", "fetch", "find", "describe", "view", "count",
    ];
    const CHANGES: [&str; 14] = [
        "create", "update", "delete", "remove", "send", "post", "publish", "write", "edit", "set",
        "add", "execute", "run", "upload",
    ];
    // Перед названием действия сервис иногда ставит раздел: «meetings-list_events».
    // У названий целиком через дефис первое слово — само действие: «create-list» создаёт.
    let section = action.rsplit_once('-').filter(|(section, name)| {
        name.contains('_') && !CHANGES.iter().any(|word| section.contains(word))
    });
    let action = section.map_or(action, |(_, name)| name);
    let mut words = Vec::new();
    let mut word = String::new();
    for sign in action.chars() {
        if !sign.is_alphanumeric() || sign.is_uppercase() && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if sign.is_alphanumeric() {
            word.extend(sign.to_lowercase());
        }
    }
    words.push(word);
    words.retain(|word| !word.is_empty());
    let Some((first, rest)) = words.split_first() else {
        return false;
    };
    // «get_post» читает пост, а «get_and_delete» — нет: после «and» идёт второе действие.
    let second = rest
        .iter()
        .skip_while(|word| !matches!(word.as_str(), "and" | "or" | "then"))
        .nth(1);
    READS.contains(&first.as_str()) && !second.is_some_and(|word| CHANGES.contains(&word.as_str()))
}

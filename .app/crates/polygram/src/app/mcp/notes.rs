//! Заметки для агентов: найти, прочитать, записать. Удаляет заметки только человек.

use serde_json::{json, Value as JsonValue};

use super::commands::{optional_str, required_str};
use crate::app::sidebar::model::{is_root_id, USER_ROOT_ID};
use crate::app::sidebar::notes::Note;
use crate::app::{persistence, PolygramApp};

/// Узлы, чьи заметки видны. Список ставит комната агента, его собственный она заменяет.
pub(super) const VISIBLE: &str = "visible_nodes";
/// Заметки, приложенные к сообщению агента: их он тоже читает.
pub(super) const ATTACHED: &str = "attached_notes";
const SHOWN: usize = 30;
const AROUND: usize = 80;

fn attached(params: &JsonValue, id: &str) -> bool {
    params.get(ATTACHED).and_then(JsonValue::as_array).is_some_and(|notes| notes.iter().any(|note| note == id))
}

fn visible(params: &JsonValue, note: &Note) -> bool {
    params.get(VISIBLE).and_then(JsonValue::as_array).is_none_or(|nodes| nodes.iter().any(|node| node == note.owner.as_str()))
}

fn snippet(text: &str, query: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    let lower: Vec<char> = letters.iter().map(|letter| letter.to_lowercase().next().unwrap_or(*letter)).collect();
    let query: Vec<char> = query.to_lowercase().chars().collect();
    let at = if query.is_empty() { 0 } else { lower.windows(query.len()).position(|part| part == query).unwrap_or(0) };
    let start = at.saturating_sub(AROUND);
    letters[start..(at + query.len() + AROUND).min(letters.len())].iter().collect::<String>().replace('\n', " ")
}

pub(super) fn find(app: &PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let query = optional_str(params, "query")?.unwrap_or_default();
    let query = query.trim();
    let owner = optional_str(params, "object_id")?.filter(|id| !id.trim().is_empty());
    let notes = &app.sidebar.notes;
    let ids = notes.search(query, |note| visible(params, note) && owner.as_ref().is_none_or(|owner| *owner == note.owner));
    let shown: Vec<JsonValue> = ids
        .iter()
        .take(SHOWN)
        .filter_map(|id| {
            let note = notes.get(id)?;
            Some(json!({ "note_id": id, "title": note.title, "folder": note.folder, "object_id": note.owner,
                "changed": note.changed.to_rfc3339(), "snippet": snippet(&note.text, query) }))
        })
        .collect();
    Ok(json!({ "total": ids.len(), "notes": shown }))
}

fn pick(app: &mut PolygramApp, params: &JsonValue) -> Result<String, String> {
    let id = match optional_str(params, "note_id")?.filter(|id| !id.trim().is_empty()) {
        Some(id) => Some(id),
        None => {
            let title = required_str(params, "title")?.trim().to_lowercase();
            let notes = &app.sidebar.notes;
            let same = notes.items().iter().filter(|(id, note)| (visible(params, note) || attached(params, id)) && note.title.to_lowercase() == title);
            let same: Vec<&String> = same.map(|(id, _)| id).collect();
            if same.len() > 1 {
                return Err("Заметок с таким названием несколько. Найди нужную через find_notes и передай note_id.".to_owned());
            }
            same.first().map(|id| (*id).clone())
        }
    };
    // Чужая заметка и отсутствующая отвечают одинаково.
    id.filter(|id| app.sidebar.notes.get(id).is_some_and(|note| visible(params, note) || attached(params, id))).ok_or_else(|| "Такой заметки нет.".to_owned())
}

pub(super) fn read(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let id = pick(app, params)?;
    let sources = app.sidebar.notes.linked_from(&id);
    let notes = &app.sidebar.notes;
    let linked: Vec<JsonValue> = sources
        .iter()
        .filter_map(|id| Some((id, notes.get(id)?)))
        .filter(|(_, note)| visible(params, note))
        .map(|(id, note)| json!({ "note_id": id, "title": note.title }))
        .collect();
    let note = notes.get(&id).ok_or("Такой заметки нет.")?;
    Ok(json!({ "note_id": id, "title": note.title, "folder": note.folder, "object_id": note.owner, "text": note.text, "linked_from": linked }))
}

pub(super) fn write(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let text = required_str(params, "text")?.to_owned();
    let append = params.get("append").and_then(JsonValue::as_bool).unwrap_or(false);
    let id = if optional_str(params, "note_id")?.is_some_and(|id| !id.trim().is_empty()) {
        pick(app, params)?
    } else {
        let title = required_str(params, "title")?.trim().to_owned();
        if title.is_empty() {
            return Err("Название заметки не должно быть пустым.".to_owned());
        }
        let owner = optional_str(params, "object_id")?.filter(|id| !id.trim().is_empty()).unwrap_or_else(|| USER_ROOT_ID.to_owned());
        if !is_root_id(&owner) && !app.canvas.objects.iter().any(|object| object.id == owner) {
            return Err(format!("Отдел или Процесс не найден: {owner}"));
        }
        let same = |note: &Note| note.owner == owner && note.title.to_lowercase() == title.to_lowercase();
        let known = app.sidebar.notes.items().iter().find(|(_, note)| same(note)).map(|(id, _)| id.clone());
        match known {
            None => {
                let id = app.sidebar.notes.add(&owner, &title, &text);
                persistence::save_now_result(app)?;
                return Ok(json!({ "note_id": id, "created": true }));
            }
            // Чужой текст не затирается по одному совпавшему названию.
            Some(_) if !append => {
                return Err("Такая заметка уже есть. Прочитай её и передай note_id с полным новым текстом или append=true.".to_owned());
            }
            Some(id) => id,
        }
    };
    let before = app.sidebar.notes.get(&id).map(|note| note.text.trim_end().to_owned()).unwrap_or_default();
    let text = if append && !before.is_empty() { format!("{before}\n\n{text}") } else { text };
    app.sidebar.notes.rewrite(&id, text);
    persistence::save_now_result(app)?;
    Ok(json!({ "note_id": id, "created": false }))
}

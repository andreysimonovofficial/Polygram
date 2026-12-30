//! Память агента: заметка «Память» у каждого Отдела и Процесса.
//!
//! Описание задаёт человек, а память агент дополняет сам после каждой задачи. Человек видит её среди
//! заметок узла и правит. Решение описано в `docs/DECISIONS/ADR-038-agent-skills-and-memory.md`.

use std::sync::Arc;

use serde_json::{json, Value as JsonValue};

use super::sidebar::notes::Note;
use super::{persistence, PolygramApp};

const TITLE: &str = "Память";
/// Память агент получает целиком в каждой задаче, поэтому она короткая.
const LIMIT: usize = 6_000;

fn strings(params: &JsonValue, name: &str) -> Vec<String> {
    let lines = params
        .get(name)
        .and_then(JsonValue::as_array)
        .into_iter()
        .flatten()
        .filter_map(JsonValue::as_str);
    lines
        .map(|line| line.trim().trim_start_matches("- ").replace('\n', " "))
        .filter(|line| !line.is_empty())
        .collect()
}

fn bare(line: &str) -> &str {
    line.trim().trim_start_matches("- ")
}

impl PolygramApp {
    fn memory_id(node: &str) -> String {
        format!("memory_{node}")
    }

    /// Заметка из копии могла получить другой номер, тогда она узнаётся по названию.
    fn node_memory_note(&self, node: &str) -> Option<(String, &Note)> {
        let (id, notes) = (Self::memory_id(node), &self.sidebar.notes);
        if let Some(note) = notes.get(&id) {
            return Some((id, note));
        }
        notes
            .items()
            .iter()
            .find(|(_, note)| note.owner == node && note.title == TITLE)
            .map(|(id, note)| (id.clone(), note.as_ref()))
    }

    pub(crate) fn node_memory(&self, node: &str) -> String {
        self.node_memory_note(node)
            .map(|(_, note)| note.text.trim().to_owned())
            .unwrap_or_default()
    }

    /// Дописывает и убирает отдельные строки: правки человека и соседней работы не затираются.
    pub(crate) fn remember_for_node(
        &mut self,
        node: &str,
        params: &JsonValue,
    ) -> Result<JsonValue, String> {
        let (add, forget) = (strings(params, "add"), strings(params, "forget"));
        if add.is_empty() && forget.is_empty() {
            return Err(
                "Передай add — новые строки или forget — устаревшие строки дословно.".to_owned(),
            );
        }
        let before = self.node_memory(node);
        let missing: Vec<&String> = forget
            .iter()
            .filter(|line| !before.lines().any(|known| bare(known) == line.as_str()))
            .collect();
        let mut lines: Vec<String> = before
            .lines()
            .filter(|line| !forget.iter().any(|old| bare(line) == old))
            .map(str::to_owned)
            .collect();
        for line in add {
            if !lines.iter().any(|known| bare(known) == line) {
                lines.push(format!("- {line}"));
            }
        }
        let text = super::mcp::tidy_note(&lines.join("\n"));
        if text.chars().count() > LIMIT && text.len() > before.len() {
            return Err(format!("Память длиннее {LIMIT} знаков. Убери через forget устаревшее и повторы, затем добавь новое."));
        }
        let result = json!({ "saved": true, "not_found": missing });
        match self.node_memory_note(node).map(|(id, _)| id) {
            Some(id) => self.sidebar.notes.rewrite(&id, text),
            None => {
                let note = Note {
                    owner: node.to_owned(),
                    title: TITLE.to_owned(),
                    text,
                    changed: chrono::Utc::now(),
                    ..Note::default()
                };
                self.sidebar
                    .notes
                    .set(Self::memory_id(node), Some(Arc::new(note)));
            }
        }
        persistence::save_now_result(self)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::super::mcp::commands::execute;
    use super::super::test_support::test_app;
    use super::*;

    #[test]
    fn an_agent_keeps_its_own_memory_beside_the_person_s_lines() {
        let (mut app, folder) = test_app("node_memory");
        for id in ["a", "b"] {
            execute(&mut app, "create_object", json!({ "id": id, "kind": "process", "name": id, "icon": "folder", "description": "Дело" })).unwrap();
        }
        let ask = |app: &mut PolygramApp, params: JsonValue| execute(app, "remember", params);
        ask(
            &mut app,
            json!({ "agent_node": "a", "add": ["Канал Buffer — «Новости»", "Лучше утром"] }),
        )
        .unwrap();
        let (id, text) = app
            .node_memory_note("a")
            .map(|(id, note)| (id, note.text.clone()))
            .unwrap();
        app.sidebar
            .notes
            .rewrite(&id, format!("{text}\n- Строка человека"));
        let answer = ask(&mut app, json!({ "agent_node": "a", "add": ["Лучше вечером"], "forget": ["Лучше утром", "Чего не было"] })).unwrap();
        assert_eq!(answer["not_found"], json!(["Чего не было"]));
        assert_eq!(
            app.node_memory("a"),
            "- Канал Buffer — «Новости»\n- Строка человека\n- Лучше вечером"
        );
        assert!(app.node_memory("b").is_empty());
        assert!(ask(
            &mut app,
            json!({ "agent_node": "a", "add": ["я".repeat(LIMIT)] })
        )
        .unwrap_err()
        .contains("forget"));
        assert!(
            ask(&mut app, json!({ "add": ["x"] })).is_err()
                && ask(
                    &mut app,
                    json!({ "agent_node": "agent-poly", "add": ["x"] })
                )
                .is_err()
        );
        drop(app);
        std::fs::remove_dir_all(folder).unwrap();
    }
}

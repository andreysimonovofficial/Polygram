//! Навыки: общая библиотека инструкций, из которой Отделу, Процессу и Поли подключают нужные.
//!
//! Навык устроен как в Agent Skills: название, короткое описание и сама инструкция. Агент видит только
//! название с описанием, а инструкцию открывает, когда задача подходит. Решение описано в
//! `docs/DECISIONS/ADR-038-agent-skills-and-memory.md`.

use serde_json::{json, Value as JsonValue};

use super::mcp::tidy_note;
use super::sidebar::model::USER_ROOT_ID;
use super::sidebar::notes::Note;
use super::{persistence, PolygramApp};

/// Папка заметок человека, в которой лежит библиотека.
pub(crate) const FOLDER: &str = "Навыки";
/// Описание агент видит всегда, поэтому оно короткое.
const ABOUT: usize = 300;
const TEXT: usize = 20_000;

fn is_skill(note: &Note) -> bool {
    note.owner == USER_ROOT_ID && (note.folder == FOLDER || note.folder.starts_with("Навыки/"))
}

/// Первый абзац навыка говорит, когда он нужен.
pub(crate) fn about(note: &Note) -> String {
    let words = note
        .text
        .lines()
        .map(str::trim)
        .skip_while(|line| line.is_empty() || line.starts_with('#'))
        .take_while(|line| !line.is_empty());
    words
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(ABOUT)
        .collect()
}

impl PolygramApp {
    /// Вся библиотека по алфавиту: номер, название, описание.
    pub(crate) fn skills(&self) -> Vec<(String, String, String)> {
        let notes = self
            .sidebar
            .notes
            .items()
            .iter()
            .filter(|(_, note)| is_skill(note));
        let mut skills: Vec<_> = notes
            .map(|(id, note)| (id.clone(), note.name(), about(note)))
            .collect();
        skills.sort_by_key(|(_, name, _)| name.to_lowercase());
        skills
    }

    /// Навыки, подключённые к узлу. Удалённый из библиотеки пропадает сам.
    pub(crate) fn skills_of(&self, node: &str) -> Vec<String> {
        let notes = &self.sidebar.notes;
        self.sidebar
            .node_config(node)
            .skills
            .into_iter()
            .filter(|id| notes.get(id).is_some_and(is_skill))
            .collect()
    }

    /// Названия и описания для правил агента и Поли.
    pub(crate) fn skill_lines(&self, node: &str) -> String {
        let own = self.skills_of(node);
        let lines = self
            .skills()
            .into_iter()
            .filter(|(id, ..)| own.contains(id))
            .map(|(id, name, about)| format!("- {name} (note_id {id}): {about}"));
        let lines: Vec<_> = lines.collect();
        if lines.is_empty() {
            return String::new();
        }
        format!("НАВЫКИ (здесь только описания; если задача подходит под навык, сначала открой его целиком через read_note и работай по нему):\n{}", lines.join("\n"))
    }

    /// Агент или Поли оформляет то, что сработало. Навык сразу подключён к своему узлу.
    pub(crate) fn save_skill(
        &mut self,
        node: &str,
        params: &JsonValue,
    ) -> Result<JsonValue, String> {
        let text = |name: &str| {
            params
                .get(name)
                .and_then(JsonValue::as_str)
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let (name, about, steps) = (
            text("name"),
            text("description").replace('\n', " "),
            tidy_note(&text("instructions")),
        );
        if name.is_empty() || about.is_empty() || steps.is_empty() {
            return Err(
                "Нужны name, description (когда навык пригодится) и instructions (шаги)."
                    .to_owned(),
            );
        }
        if about.chars().count() > ABOUT || steps.chars().count() > TEXT {
            return Err(format!(
                "Описание короче {ABOUT} знаков, инструкция короче {TEXT}."
            ));
        }
        let whole = format!("{about}\n\n{steps}");
        let same = self
            .skills()
            .into_iter()
            .find(|(_, known, _)| known.to_lowercase() == name.to_lowercase());
        let mut config = self.sidebar.node_config(node);
        let (id, created) = match same {
            Some((id, ..)) if config.skills.contains(&id) => {
                self.sidebar.notes.rewrite(&id, whole);
                (id, false)
            }
            // Чужим навыком пользуются другие узлы: переписать его может только человек.
            Some(_) => return Err("Навык с таким названием уже есть в библиотеке, но тебе не подключён. Назови свой иначе.".to_owned()),
            None => {
                let id = self.sidebar.notes.add(USER_ROOT_ID, &name, &whole);
                self.sidebar.notes.put_in_folder(&id, FOLDER);
                config.skills.push(id.clone());
                self.sidebar.set_node_config(node, config);
                (id, true)
            }
        };
        persistence::save_now_result(self)?;
        Ok(
            json!({ "note_id": id, "created": created, "message": "Навык сохранён и подключён к этому узлу. Скажи человеку о нём одной фразой." }),
        )
    }
}

/// Заголовок SKILL.md: название и описание между строками «---».
fn parse_file(text: &str) -> Option<(String, String, String)> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (head, body) = text.strip_prefix("---\n")?.split_once("\n---")?;
    let mut fields = [String::new(), String::new()];
    let mut now = None;
    for line in head.lines() {
        // Продолжение длинного значения начинается с отступа.
        if line.starts_with([' ', '\t']) {
            if let Some(field) = now.and_then(|index: usize| fields.get_mut(index)) {
                *field = format!("{field} {}", line.trim()).trim().to_owned();
            }
            continue;
        }
        let (key, value) = line.split_once(':').unwrap_or((line, ""));
        now = ["name", "description"]
            .iter()
            .position(|known| *known == key.trim());
        if let Some(index) = now {
            let value = value.trim();
            fields[index] = if [">", "|", ">-", "|-"].contains(&value) {
                String::new()
            } else {
                value.trim_matches(['"', '\'']).to_owned()
            };
        }
    }
    let [name, about] = fields;
    let body = body
        .split_once('\n')
        .map_or("", |(_, body)| body)
        .trim()
        .to_owned();
    (!name.is_empty() && !about.is_empty() && !body.is_empty()).then_some((name, about, body))
}

impl PolygramApp {
    /// Готовый навык из файла SKILL.md.
    pub(crate) fn import_skill(&mut self, path: &std::path::Path) -> Result<String, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|_| "Файл не прочитан: нужен текст SKILL.md.".to_owned())?;
        let (name, about, body) = parse_file(&text).ok_or("Это не навык: в начале файла нужны строки name и description между «---», а после них инструкция.")?;
        let folder = path.parent().filter(|_| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
        });
        let more = folder
            .and_then(|folder| std::fs::read_dir(folder).ok())
            .is_some_and(|files| files.flatten().count() > 1);
        if more {
            return Err("У этого навыка есть свои файлы и программы. Добавьте его в Claude: claude.ai, «Настройки», «Навыки», и он появится в этом списке.".to_owned());
        }
        if self
            .skills()
            .iter()
            .any(|(_, known, _)| known.to_lowercase() == name.to_lowercase())
        {
            return Err(format!("Навык «{name}» уже есть."));
        }
        let id = self.sidebar.notes.add(
            USER_ROOT_ID,
            &name,
            &format!(
                "{}\n\n{body}",
                about.chars().take(ABOUT).collect::<String>()
            ),
        );
        self.sidebar.notes.put_in_folder(&id, FOLDER);
        persistence::save_now_result(self)?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::super::mcp::commands::execute;
    use super::super::sidebar::model::AGENT_ROOT_ID;
    use super::super::test_support::test_app;
    use super::*;

    #[test]
    fn a_ready_skill_is_read_from_its_file() {
        let text = "---\r\nname: brand-voice\r\ndescription: >\r\n  Когда пишешь\r\n  от имени бренда\r\nlicense: MIT\r\n---\r\n\r\n# Голос\r\n1. Коротко\r\n";
        assert_eq!(
            parse_file(text),
            Some((
                "brand-voice".to_owned(),
                "Когда пишешь от имени бренда".to_owned(),
                "# Голос\n1. Коротко".to_owned()
            ))
        );
        assert!(parse_file("# Просто текст").is_none());
    }

    #[test]
    fn an_agent_writes_a_skill_and_only_its_node_sees_it() {
        let (mut app, folder) = test_app("skills");
        for id in ["a", "b"] {
            execute(&mut app, "create_object", json!({ "id": id, "kind": "process", "name": id, "icon": "folder", "description": "Дело" })).unwrap();
        }
        let save = |app: &mut PolygramApp, node: &str, steps: &str| {
            execute(
                app,
                "save_skill",
                json!({ "agent_node": node, "name": "Пост с фото", "description": "Когда нужен пост с фото", "instructions": steps }),
            )
        };
        let id = save(&mut app, "a", "1. Найти фото").unwrap()["note_id"]
            .as_str()
            .unwrap()
            .to_owned();
        let lines = app.skill_lines("a");
        assert!(
            lines.contains("Когда нужен пост с фото") && !lines.contains("Найти фото"),
            "текст открывают по задаче"
        );
        assert!(app.skill_lines("b").is_empty() && app.skill_lines(AGENT_ROOT_ID).is_empty());

        let read = |app: &mut PolygramApp, node: &str| {
            execute(
                app,
                "read_note",
                json!({ "agent_node": node, "note_id": id }),
            )
        };
        assert!(read(&mut app, "a").unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("Найти фото"));
        assert!(read(&mut app, "b").is_err(), "неподключённый навык закрыт");
        assert!(execute(
            &mut app,
            "write_note",
            json!({ "agent_node": "a", "note_id": id, "text": "x" })
        )
        .is_err());

        assert_eq!(
            save(&mut app, "a", "1. Снять самим").unwrap()["created"],
            false
        );
        assert_eq!(app.skills().len(), 1);
        assert!(
            save(&mut app, "b", "1. Своё").is_err(),
            "чужой навык не переписать"
        );
        assert!(
            execute(
                &mut app,
                "save_skill",
                json!({ "name": "x", "description": "x", "instructions": "x" })
            )
            .is_err(),
            "без узла навык некому подключить"
        );
        assert!(save(&mut app, AGENT_ROOT_ID, "1. x").is_err());

        app.sidebar.notes.remove(&id);
        assert!(app.skills_of("a").is_empty());
        drop(app);
        std::fs::remove_dir_all(folder).unwrap();
    }
}

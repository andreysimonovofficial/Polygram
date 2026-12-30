//! Описание Отдела и Процесса — инструкция агенту, описание показателя — как выглядит готово.
//! Файлы, папки и ссылки человек кладёт прямо в текст.

use std::path::Path;

use polygram_core::{
    geometry::{EntryGeom, ObjectGeom},
    NodeKind,
};

use super::{open_path::is_network, PolygramApp};

/// Отдел видит, что считается готовым у его Процессов, коротко: целиком это знает сам Процесс.
const SHORT: usize = 300;

/// Новая строка с путём в конце текста.
pub(crate) fn add_line(text: &mut String, line: &str) {
    let kept = text.trim_end().len();
    text.truncate(kept);
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(line);
}

/// Пути к существующим файлам и папкам этого компьютера, названные в тексте.
fn paths_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines() {
        let starts = line.match_indices(":\\").filter_map(|(colon, _)| {
            let start = colon.checked_sub(1)?;
            line.as_bytes()[start]
                .is_ascii_alphabetic()
                .then_some(start)
        });
        for start in starts {
            let mut path = line[start..]
                .split(['"', '`', '»', '<', '>', '|', '*', '?'])
                .next()
                .unwrap_or_default()
                .trim_end();
            // В пути бывают пробелы, а после него — обычные слова: берём самое длинное, что есть на диске.
            loop {
                let clean = path.trim_end_matches([',', '.', ';', ')']);
                if clean.len() > 3 && !is_network(Path::new(clean)) && Path::new(clean).exists() {
                    found.push(clean.to_owned());
                    break;
                }
                match path.rfind(char::is_whitespace) {
                    Some(space) => path = path[..space].trim_end(),
                    None => break,
                }
            }
        }
    }
    found
}

impl PolygramApp {
    /// Человек сохранил описание. Агент откроет только те файлы, которые добавил человек:
    /// путь, вписанный другим агентом, доступа не даёт.
    pub(crate) fn person_described(&mut self, before: &str, after: &str) {
        let known = paths_in(before);
        self.sidebar.given_files.extend(
            paths_in(after)
                .into_iter()
                .filter(|path| !known.contains(path)),
        );
    }

    /// Файлы и папки из описаний узла, отделов над ним и показателей.
    pub(crate) fn described_files(&self, node: &str) -> Vec<String> {
        if self.sidebar.given_files.is_empty() {
            return Vec::new();
        }
        let objects = self.engine.geometry().objects;
        let Some(object) = objects.iter().find(|object| object.id == node) else {
            return Vec::new();
        };
        let mut texts: Vec<&str> = above(&objects, object)
            .into_iter()
            .chain([object])
            .map(|object| object.description.as_str())
            .collect();
        texts.extend(
            object
                .requests
                .iter()
                .chain(&object.results)
                .map(|entry| entry.description.as_str()),
        );
        self.sidebar
            .given_files
            .iter()
            .filter(|path| texts.iter().any(|text| text.contains(path.as_str())))
            .cloned()
            .collect()
    }

    /// Описания отделов над узлом: их правила общие для всех внутри.
    pub(super) fn rules_above(&self, node: &str) -> String {
        let objects = self.engine.geometry().objects;
        let Some(object) = objects.iter().find(|object| object.id == node) else {
            return String::new();
        };
        let lines: String = above(&objects, object)
            .into_iter()
            .filter(|object| !object.description.trim().is_empty())
            .map(|object| format!("Отдел «{}»:\n{}\n", object.name, object.description.trim()))
            .collect();
        if lines.is_empty() {
            return lines;
        }
        format!("\nОБЩИЕ ПРАВИЛА ОТДЕЛОВ ВЫШЕ (если расходятся с твоим описанием, верно твоё):\n{lines}")
    }

    /// Как человек описал готовое: у Процесса целиком, у Отдела — коротко по его Процессам.
    pub(super) fn ready_when(&self, node: &str) -> String {
        let objects = self.engine.geometry().objects;
        let Some(object) = objects.iter().find(|object| object.id == node) else {
            return String::new();
        };
        let mut lines = String::new();
        if object.kind == NodeKind::Process {
            for (side, entries) in [("Запрос", &object.requests), ("Результат", &object.results)]
            {
                for entry in entries
                    .iter()
                    .filter(|entry| !entry.description.trim().is_empty())
                {
                    lines.push_str(&format!(
                        "- {side} «{}»: {}\n",
                        title(entry),
                        entry.description.trim().replace('\n', "\n  ")
                    ));
                }
            }
        } else {
            for process in objects.iter().filter(|child| {
                child.kind == NodeKind::Process && child.parent.as_deref() == Some(node)
            }) {
                for entry in process
                    .results
                    .iter()
                    .filter(|entry| !entry.description.trim().is_empty())
                {
                    let words = entry
                        .description
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    let cut = if words.chars().count() > SHORT {
                        "…"
                    } else {
                        ""
                    };
                    lines.push_str(&format!(
                        "- «{}», «{}»: {}{cut}\n",
                        process.name,
                        title(entry),
                        words.chars().take(SHORT).collect::<String>()
                    ));
                }
            }
        }
        if lines.is_empty() {
            return lines;
        }
        format!(
            "\nКАК ВЫГЛЯДИТ ГОТОВО (описал человек. До начала открой названные здесь файлы и ссылки: это примеры. \
             Перед отметкой результата сверь работу с каждым пунктом):\n{lines}"
        )
    }
}

fn title(entry: &EntryGeom) -> &str {
    if entry.title.is_empty() {
        &entry.name
    } else {
        &entry.title
    }
}

/// Отделы над узлом, начиная с самого верхнего.
fn above<'a>(objects: &'a [ObjectGeom], object: &ObjectGeom) -> Vec<&'a ObjectGeom> {
    let mut found = Vec::new();
    let mut parent = object.parent.as_deref();
    while let Some(next) = parent.and_then(|id| objects.iter().find(|object| object.id == id)) {
        if found.len() > objects.len() {
            break;
        }
        found.push(next);
        parent = next.parent.as_deref();
    }
    found.reverse();
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_app;
    use polygram_core::{Command, Scope};
    use serde_json::json;

    #[test]
    fn a_description_brings_its_files_and_rules_to_the_agent() {
        let (mut app, directory) = test_app("description");
        for (id, name, kind, parent) in [
            ("10", "Маркетинг", NodeKind::Department, None),
            ("11", "Посты", NodeKind::Process, Some("10")),
        ] {
            app.apply_cmd(Command::AddObject {
                id: Some(id.to_owned()),
                name: name.to_owned(),
                kind,
                author: None,
                at: None,
                parent: parent.map(str::to_owned),
                direction: None,
                icon: None,
                description: None,
            });
        }
        let sample = directory.join("Хороший пост.txt");
        let secret = directory.join("secret.txt");
        for path in [&sample, &secret] {
            std::fs::write(path, "текст").unwrap();
        }
        let (sample, secret) = (
            sample.to_string_lossy().into_owned(),
            secret.to_string_lossy().into_owned(),
        );
        assert_eq!(
            paths_in(&format!("Как в {sample}, но короче. И `{secret}`")),
            [sample.clone(), secret.clone()]
        );
        assert!(paths_in("Время 12:\\ и Q:\\нет такого.txt, https://polygram.id").is_empty());

        crate::app::mcp::commands::execute(&mut app, "add_metric", json!({
            "object_id": "11", "id": "posts", "name": "Посты", "direction": "result", "unit": "шт", "description": format!("Один пост. {secret}")
        })).unwrap();
        crate::app::mcp::commands::execute(
            &mut app,
            "set_description",
            json!({ "object_id": "10", "description": "Пишем на «Вы»" }),
        )
        .unwrap();
        assert!(
            app.described_files("11").is_empty(),
            "путь от агента файл не открывает"
        );

        // Человек добавил пример в то же описание: открыт только он.
        app.open_metric(&crate::app::dialogs::MetricTarget {
            object_id: "11".to_owned(),
            direction: polygram_core::Direction::Result,
            entry_id: "posts".to_owned(),
        });
        let mut dialog = app.dialogs.metric.take().unwrap();
        add_line(&mut dialog.draft.description, &sample);
        app.save_metric(&dialog).unwrap();
        assert_eq!(app.described_files("11"), [sample.clone()]);

        let target =
            crate::app::sidebar::model::SidebarTarget::resolve(&app.canvas.objects, Some("11"));
        let rules = app.node_rules(&target).unwrap();
        assert!(
            rules.contains("Пишем на «Вы»")
                && rules.contains("КАК ВЫГЛЯДИТ ГОТОВО")
                && rules.contains(&sample),
            "{rules}"
        );
        assert!(app
            .ready_when("10")
            .contains("«Посты», «Посты»: Один пост."));

        app.engine
            .apply(
                Scope::Root,
                Command::SetEntryDescription {
                    object: "11".to_owned(),
                    entry: "posts".to_owned(),
                    direction: polygram_core::Direction::Result,
                    description: "Один пост".to_owned(),
                },
            )
            .unwrap();
        assert!(
            app.described_files("11").is_empty(),
            "убранный из описания файл снова закрыт"
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

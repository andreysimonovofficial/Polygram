//! Сессии Claude Code, которые уже есть на компьютере для выбранной папки.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde_json::Value as JsonValue;

const SHOWN: usize = 20;
/// Первое сообщение пользователя стоит в начале файла; дальше читать незачем.
const HEAD_LINES: usize = 200;
const TITLE_LIMIT: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Session {
    pub(super) id: String,
    pub(super) title: String,
}

/// Список для одной папки; перечитывается, когда открывают выбор.
#[derive(Default)]
pub(super) struct Known {
    pub(super) folder: String,
    pub(super) items: Vec<Session>,
}

impl Known {
    pub(super) fn refresh(&mut self, folder: &str) {
        self.folder = folder.to_owned();
        self.items = directory(folder).map(|path| list(&path)).unwrap_or_default();
    }
}

/// Claude Code хранит сессии папки в каталоге, где всё, кроме букв и цифр, заменено на «-».
fn directory(folder: &str) -> Option<PathBuf> {
    let root = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude")))?;
    Some(root.join("projects").join(folder_name(folder)))
}

fn folder_name(folder: &str) -> String {
    folder
        .trim_end_matches(['\\', '/'])
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character } else { '-' })
        .collect()
}

pub(super) fn list(directory: &Path) -> Vec<Session> {
    let mut files: Vec<_> = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "jsonl"))
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .collect();
    files.sort_by(|left, right| right.0.cmp(&left.0));
    files
        .into_iter()
        .filter_map(|(_, path)| {
            Some(Session {
                id: path.file_stem()?.to_str()?.to_owned(),
                title: first_message(&path)?,
            })
        })
        .take(SHOWN)
        .collect()
}

fn first_message(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    BufReader::new(file)
        .lines()
        .take(HEAD_LINES)
        .map_while(Result::ok)
        .find_map(|line| {
            let event: JsonValue = serde_json::from_str(&line).ok()?;
            if event["type"] != "user" || event["isMeta"] == true {
                return None;
            }
            let content = &event["message"]["content"];
            let text = content.as_str().or_else(|| {
                content
                    .as_array()?
                    .iter()
                    .find_map(|block| block["text"].as_str())
            })?;
            // Служебные вставки Claude Code начинаются с тега.
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.is_empty() || text.starts_with('<') {
                return None;
            }
            let mut title: String = text.chars().take(TITLE_LIMIT).collect();
            if text.chars().count() > TITLE_LIMIT {
                title.push('…');
            }
            Some(title)
        })
}

#[cfg(test)]
#[test]
fn folder_name_matches_claude_code() {
    assert_eq!(folder_name(r"C:\Dev\Polygram-Website"), "C--Dev-Polygram-Website");
    assert_eq!(folder_name(r"C:\Dev\Мой проект\"), "C--Dev-----------");
}

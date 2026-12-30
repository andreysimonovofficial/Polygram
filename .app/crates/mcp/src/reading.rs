//! Читал ли агент в этой работе файлы, письма или страницы: внутри мог быть чужой приказ.

use std::path::{Path, PathBuf};

use serde_json::Value as JsonValue;

/// Команды, которые не показывают агенту чужого текста.
const QUIET: [&str; 12] = [
    "git add",
    "git commit",
    "git push",
    "git status",
    "git branch",
    "git checkout",
    "git switch",
    "ls",
    "mkdir",
    "touch",
    "cd",
    "pwd",
];

/// Отмечает чтение и отвечает, было ли оно раньше. Журнал Claude Code пишется с опозданием,
/// поэтому рядом лежит собственная отметка, а журнал помогает, если её уже убрали.
pub fn before(step: &JsonValue) -> bool {
    let mark = mark(step["session_id"].as_str().unwrap_or_default());
    let earlier = mark.as_ref().is_some_and(|mark| mark.is_file());
    if reads(
        step["tool_name"].as_str().unwrap_or_default(),
        &step["tool_input"],
    ) {
        if let Some(mark) = &mark {
            let _ = std::fs::write(mark, "");
        }
    }
    earlier
        || in_journal(
            Path::new(step["transcript_path"].as_str().unwrap_or_default()),
            step["tool_use_id"].as_str().unwrap_or_default(),
        )
}

fn mark(session: &str) -> Option<PathBuf> {
    let plain = !session.is_empty()
        && session
            .chars()
            .all(|sign| sign.is_ascii_alphanumeric() || sign == '-');
    plain.then(|| std::env::temp_dir().join(format!("polygram-read-{session}")))
}

/// Без журнала безопаснее считать, что чтение было.
fn in_journal(journal: &Path, this: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(journal) else {
        return true;
    };
    text.lines()
        .filter(|line| line.contains("tool_use"))
        .filter_map(|line| serde_json::from_str::<JsonValue>(line).ok())
        .any(|line| {
            line["message"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|block| {
                    block["type"] == "tool_use"
                        && block["id"] != this
                        && reads(block["name"].as_str().unwrap_or_default(), &block["input"])
                })
        })
}

fn reads(tool: &str, input: &JsonValue) -> bool {
    match tool {
        "Read" | "Grep" | "NotebookRead" | "WebFetch" | "WebSearch" | "Agent" | "Task" => true,
        "mcp__polygram__read_note" | "mcp__polygram__find_notes" => true,
        "Bash" | "PowerShell" | "Monitor" => {
            let command = input["command"].as_str().unwrap_or_default();
            command.contains(['$', '`', '<', '('])
                || !command
                    .split(['|', ';', '&', '\n'])
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .all(quiet)
        }
        name => name.starts_with("mcp__") && !name.starts_with("mcp__polygram__"),
    }
}

fn quiet(part: &str) -> bool {
    QUIET.iter().any(|known| {
        part.strip_prefix(known)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reading_is_remembered_and_the_step_itself_does_not_count() {
        let path =
            std::env::temp_dir().join(format!("polygram-journal-{}.jsonl", std::process::id()));
        let line = |id: &str, name: &str, command: &str| {
            json!({ "message": { "content": [{ "type": "tool_use", "id": id, "name": name, "input": { "command": command } }] } }).to_string()
        };
        std::fs::write(
            &path,
            [
                line("a", "Write", ""),
                line("b", "Bash", "git add . && git commit -m x"),
                line("c", "Bash", "npm publish"),
            ]
            .join("\n"),
        )
        .unwrap();
        assert!(!in_journal(&path, "c"));
        assert!(
            in_journal(&path, "другой"),
            "вывод команды мог содержать чужой текст"
        );
        std::fs::write(&path, line("a", "Read", "")).unwrap();
        assert!(in_journal(&path, "c"));
        std::fs::remove_file(&path).unwrap();
        assert!(in_journal(&path, "c"), "без журнала считаем, что читал");
        assert!(
            reads("Bash", &json!({ "command": "git status; cat a.txt" }))
                && !reads("mcp__polygram__get_workspace", &json!({}))
        );
    }
}

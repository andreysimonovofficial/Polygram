//! Запуск Codex CLI в папке узла и перевод его JSONL событий в состояние чата.

use super::*;

pub(super) fn program() -> Result<PathBuf, String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(
            std::env::var_os("LOCALAPPDATA")
                .map(|root| PathBuf::from(root).join("Microsoft/WindowsApps")),
        )
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("codex.exe"))
        .find(|program| program.is_file())
        .or_else(codex_from_windows_app)
        .ok_or_else(|| {
            "Codex CLI не найден. Установите Codex и войдите в аккаунт ChatGPT.".to_owned()
        })
}

fn codex_from_windows_app() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let output = std::process::Command::new("where.exe")
            .arg("codex.exe")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let path = PathBuf::from(path);
        return (output.status.success() && path.is_file()).then_some(path);
    }
    #[cfg(not(windows))]
    None
}

pub(super) fn arguments(request: &Request, start: &Start) -> Vec<String> {
    let mut args = vec![
        "exec".to_owned(),
        "--json".to_owned(),
        "--cd".to_owned(),
        request.folder.clone(),
        "--skip-git-repo-check".to_owned(),
        "--ignore-user-config".to_owned(),
    ];
    args.extend([
        "--config".to_owned(),
        "approval_policy=\"never\"".to_owned(),
    ]);
    if request.autopilot {
        args.push("--dangerously-bypass-approvals-and-sandbox".to_owned());
    } else {
        let sandbox = if request.access == ClaudeAccess::Read {
            "read-only"
        } else {
            "workspace-write"
        };
        args.extend(["--sandbox".to_owned(), sandbox.to_owned()]);
    }
    let server = agent::local_server(&request.target_id, request.hop, &request.chat_session);
    let command = server["command"].as_str().unwrap_or_default();
    let args_json = serde_json::to_string(&server["args"]).unwrap_or_else(|_| "[]".to_owned());
    let env = server["env"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| {
            format!(
                "{} = {}",
                serde_json::to_string(key).unwrap_or_default(),
                serde_json::to_string(value).unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    args.extend([
        "--config".to_owned(),
        format!(
            "mcp_servers.polygram.command={}",
            serde_json::to_string(command).unwrap_or_default()
        ),
    ]);
    args.extend([
        "--config".to_owned(),
        format!("mcp_servers.polygram.args={args_json}"),
    ]);
    args.extend([
        "--config".to_owned(),
        format!("mcp_servers.polygram.env={{{env}}}"),
    ]);
    args.extend([
        "--config".to_owned(),
        "mcp_servers.polygram.enabled=true".to_owned(),
    ]);
    args.extend([
        "--config".to_owned(),
        "mcp_servers.polygram.required=true".to_owned(),
    ]);
    match start {
        Start::New => args.push("-".to_owned()),
        Start::Continue(session) => args.extend([
            "resume".to_owned(),
            session.strip_prefix("codex:").unwrap_or(session).to_owned(),
            "-".to_owned(),
        ]),
        Start::Branch(step) => args.extend([
            "fork".to_owned(),
            step.session
                .strip_prefix("codex:")
                .unwrap_or(&step.session)
                .to_owned(),
            "-".to_owned(),
        ]),
    }
    args
}

pub(super) fn parse(line: &str) -> Vec<Event> {
    let Ok(event) = serde_json::from_str::<JsonValue>(line) else {
        return Vec::new();
    };
    let item = &event["item"];
    match event["type"].as_str().unwrap_or_default() {
        "thread.started" => vec![Event::Session(format!(
            "codex:{}",
            event["thread_id"].as_str().unwrap_or_default()
        ))],
        "item.started" => {
            let activity = match item["type"].as_str().unwrap_or_default() {
                "command_execution" => "выполняет команду",
                "file_change" => "правит файлы",
                "mcp_tool_call" => "работает с картой",
                _ => "работает",
            };
            vec![Event::Activity(activity.to_owned())]
        }
        "item.completed" if item["type"] == "agent_message" => {
            let text = item["text"].as_str().unwrap_or_default().to_owned();
            vec![
                Event::Message(item["id"].as_str().unwrap_or_default().to_owned()),
                Event::Text { fresh: true, text },
            ]
        }
        "turn.completed" => {
            let error = event["error"]["message"]
                .as_str()
                .or_else(|| event["turn"]["error"]["message"].as_str());
            let error = error.map(|error| {
                if error.to_lowercase().contains("thread")
                    && error.to_lowercase().contains("not found")
                {
                    LOST
                } else {
                    error
                }
            });
            let usage = Usage {
                read: event["usage"]["input_tokens"].as_u64().unwrap_or_default(),
                written: event["usage"]["output_tokens"].as_u64().unwrap_or_default(),
                ..Usage::default()
            };
            let mut result = vec![Event::Finished {
                result: error
                    .map_or_else(|| Ok("Готово.".to_owned()), |error| Err(error.to_owned())),
                session: String::new(),
                asked: None,
            }];
            if usage.tokens() > 0 {
                result.insert(
                    0,
                    Event::Spent {
                        total: usage,
                        own: usage,
                    },
                );
            }
            result
        }
        "error" => vec![Event::Finished {
            result: Err(event["message"].as_str().map_or_else(
                || "Ошибка Codex.".to_owned(),
                |error| {
                    if error.to_lowercase().contains("thread")
                        && error.to_lowercase().contains("not found")
                    {
                        LOST.to_owned()
                    } else {
                        error.to_owned()
                    }
                },
            )),
            session: String::new(),
            asked: None,
        }],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_jsonl_messages_keep_session_and_finish_successfully() {
        assert_eq!(
            parse(r#"{"type":"thread.started","thread_id":"thread-7"}"#),
            [Event::Session("codex:thread-7".to_owned())]
        );
        assert_eq!(
            parse(
                r#"{"type":"item.completed","item":{"id":"answer-1","type":"agent_message","text":"Готово","phase":"final_answer"}}"#
            ),
            [
                Event::Message("answer-1".to_owned()),
                Event::Text {
                    fresh: true,
                    text: "Готово".to_owned()
                }
            ]
        );
        assert_eq!(
            parse(r#"{"type":"turn.completed","usage":{"input_tokens":4,"output_tokens":2}}"#),
            [
                Event::Spent {
                    total: Usage {
                        read: 4,
                        written: 2,
                        ..Usage::default()
                    },
                    own: Usage {
                        read: 4,
                        written: 2,
                        ..Usage::default()
                    }
                },
                Event::Finished {
                    result: Ok("Готово.".to_owned()),
                    session: String::new(),
                    asked: None
                }
            ]
        );
    }
}

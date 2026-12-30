//! Проверка шага Claude Code перед выполнением: важный шаг ждёт кнопки «Разрешить» в Polygram.
//!
//! Claude Code запускает программу перед командой или действием во внешнем сервисе и передаёт
//! их через стандартный ввод. Ничего не ответить значит оставить решение обычным правам доступа.

use std::io::Read;

use serde_json::{json, Value as JsonValue};

use crate::{reading, service_action::reads, similar};

/// Слова человека, который не разрешил шаг.
const ANSWER: &str = "POLYGRAM_ANSWER";
/// Правила «разрешать подобное», список JSON.
const ALLOWED: &str = "POLYGRAM_ALLOWED";
/// Что выдано узлу, список JSON: сервис целиком или его отдельный инструмент «сервис__инструмент».
const CONNECTIONS: &str = "POLYGRAM_CONNECTIONS";

/// Браузер человека: имя, под которым его даёт Claude Code.
const CHROME: &str = "claude-in-chrome";

/// Что известно о работе, кроме самого шага.
#[derive(Default)]
struct Context {
    /// Слова человека, который не разрешил шаг.
    words: String,
    rules: Vec<String>,
    connections: Vec<String>,
    /// Агент уже читал файлы, письма или страницы: внутри мог быть чужой приказ.
    has_read: bool,
}

/// `arguments`: доступ и, если человек уже ответил, номер шага и ответ `allow` или `deny`.
pub fn run(arguments: &[String]) -> anyhow::Result<()> {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text)?;
    // Непонятный шаг тоже спрашивает человека.
    let step = serde_json::from_str(&text).unwrap_or_default();
    let list = |name: &str| -> Vec<String> {
        std::env::var(name)
            .ok()
            .and_then(|list| serde_json::from_str(&list).ok())
            .unwrap_or_default()
    };
    let context = Context {
        words: std::env::var(ANSWER).unwrap_or_default(),
        rules: list(ALLOWED),
        connections: list(CONNECTIONS),
        has_read: reading::before(&step),
    };
    if let Some((decision, reason)) = decide(arguments, &step, &context) {
        let answer = json!({
            "hookEventName": "PreToolUse", "permissionDecision": decision, "permissionDecisionReason": reason,
        });
        println!("{}", json!({ "hookSpecificOutput": answer }));
    }
    Ok(())
}

fn decide(
    arguments: &[String],
    step: &JsonValue,
    context: &Context,
) -> Option<(&'static str, String)> {
    let (words, rules) = (&context.words, &context.rules);
    let argument = |index: usize| arguments.get(index).map_or("", String::as_str);
    let tool = step["tool_name"].as_str().unwrap_or_default();
    // Имя подключения стоит между «mcp__» и названием действия.
    let service = tool
        .strip_prefix("mcp__")
        .and_then(|name| name.rsplit_once("__"))
        .map(|(service, _)| service);
    if service
        .is_some_and(|service| service != "polygram" && service.to_lowercase().contains("polygram"))
    {
        return Some(("deny", "Это подключение ведёт к другой карте. Работай только со своей: инструменты mcp__polygram.".to_owned()));
    }
    if service.is_some_and(|service| {
        service != "polygram"
            && !context
                .connections
                .iter()
                .any(|chosen| chosen == service || tool.strip_prefix("mcp__") == Some(chosen))
    }) {
        return Some((
            "deny",
            "Этот инструмент узлу не выдан. Его выдаёт человек: скажи, какой нужен и зачем."
                .to_owned(),
        ));
    }
    let id = step["tool_use_id"].as_str().unwrap_or_default();
    if !id.is_empty() && argument(1) == id {
        return Some(match argument(2) {
            "allow" => ("allow", "Человек разрешил этот шаг.".to_owned()),
            _ if words.is_empty() => (
                "deny",
                "Человек не разрешил этот шаг. Не обходи отказ другим способом.".to_owned(),
            ),
            _ => (
                "deny",
                format!("Человек не разрешил этот шаг и ответил:\n{words}"),
            ),
        });
    }
    if !matches!(tool, "Bash" | "PowerShell" | "Monitor") && service.is_none() {
        return None;
    }
    // Комнату агента на карте охраняет сам Polygram.
    if tool.starts_with("mcp__polygram__") {
        return None;
    }
    let command = step["tool_input"]["command"].as_str().unwrap_or_default();
    let looks = service == Some(CHROME) && looks_at_page(tool, &step["tool_input"]);
    let dangerous = match service {
        Some(CHROME) => !looks,
        Some(_) => !reads(tool.rsplit("__").next().unwrap_or(tool)),
        None => leaves_the_computer(command),
    };
    if argument(0) == "helper" && dangerous && service.is_some() {
        return Some((
            "deny",
            "Помощник Поли в сервисах только читает. Напиши в ответе, что нужно сделать."
                .to_owned(),
        ));
    }
    // Автопилот принимает все риски: его включил человек, и вопросов он не задаёт.
    if argument(0) == "autopilot" {
        return None;
    }
    // После чужого текста постоянное разрешение на опасный шаг не действует.
    let doubtful = dangerous && context.has_read;
    if !doubtful
        && (!matches!(argument(0), "read" | "helper")
            && similar::allowed(rules, tool, command, harmless)
            || tool.starts_with("mcp__") && similar::allowed(rules, tool, "", harmless))
    {
        return Some(("allow", "Человек разрешил такие шаги.".to_owned()));
    }
    let important = if let Some(name) = tool.strip_prefix("mcp__") {
        let action = name.rsplit("__").next().unwrap_or(name);
        if looks || service != Some(CHROME) && reads(action) {
            return Some(("allow", String::new()));
        }
        true
    } else {
        match argument(0) {
            // «Только читать» команды и так отклоняет.
            "read" | "helper" => false,
            "auto" => dangerous,
            _ => !harmless(command),
        }
    };
    if !important {
        return None;
    }
    // Помощник внутри Claude Code остановиться и подождать не может.
    if step["agent_id"].as_str().is_some_and(|id| !id.is_empty()) {
        return Some((
            "deny",
            "Этот шаг ждёт разрешения человека. Верни его главному агенту: пусть выполнит сам."
                .to_owned(),
        ));
    }
    Some(("defer", String::new()))
}

/// Открыть и прочитать страницу можно сразу. Нажатие, ввод и код на странице меняют чужое от имени человека.
fn looks_at_page(tool: &str, input: &JsonValue) -> bool {
    const LOOKS: [&str; 9] = [
        "tabs_context_mcp",
        "tabs_create_mcp",
        "tabs_close_mcp",
        "navigate",
        "read_page",
        "get_page_text",
        "find",
        "read_console_messages",
        "resize_window",
    ];
    const SEES: [&str; 5] = ["screenshot", "zoom", "scroll", "scroll_to", "wait"];
    match tool.rsplit("__").next().unwrap_or(tool) {
        "computer" => SEES.contains(&input["action"].as_str().unwrap_or_default()),
        action => LOOKS.contains(&action),
    }
}

/// Команда только смотрит или раскладывает файлы: дальше решает сам Claude Code.
fn harmless(command: &str) -> bool {
    const PROGRAMS: [&str; 19] = [
        "ls", "cat", "head", "tail", "pwd", "echo", "grep", "rg", "wc", "sort", "uniq", "diff",
        "file", "stat", "mkdir", "touch", "cp", "mv", "cd",
    ];
    const GIT: [&str; 6] = ["status", "log", "diff", "show", "blame", "ls-files"];
    if command.trim().is_empty() || command.contains(['>', '<', '`', '$', '(', '{']) {
        return false;
    }
    command
        .split(['|', ';', '&', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .all(|part| {
            let mut words = part.split_whitespace();
            match (words.next(), words.next()) {
                (Some("git"), Some(action)) => {
                    GIT.contains(&action)
                        && !part.contains("--output")
                        && !part.contains("--ext-diff")
                }
                (Some("sort"), _) => !part.contains(" -o") && !part.contains("--output"),
                (Some("rg"), _) => !part.contains("--pre"),
                (Some(program), _) => PROGRAMS.contains(&program),
                _ => false,
            }
        })
}

/// Команда выходит за пределы компьютера или безвозвратно меняет историю. Опасное удаление
/// и обход этого списка дополнительно останавливает проверка самого Claude Code.
fn leaves_the_computer(command: &str) -> bool {
    const STEPS: [&[&str]; 31] = [
        &["git", "push"],
        &["git", "reset", "--hard"],
        &["git", "clean"],
        &["git", "filter-branch"],
        &["git", "send-email"],
        &["gh", "pr"],
        &["gh", "release"],
        &["gh", "issue"],
        &["gh", "repo"],
        &["gh", "api"],
        &["gh", "gist"],
        &["gh", "workflow"],
        &["gh", "secret"],
        &["publish"],
        &["deploy"],
        &["docker", "push"],
        &["terraform"],
        &["kubectl"],
        &["helm"],
        &["aws"],
        &["gcloud"],
        &["az"],
        &["twine"],
        &["ssh"],
        &["scp"],
        &["sftp"],
        &["rsync"],
        &["rclone"],
        &["sendmail"],
        &["send-mailmessage"],
        &["-method"],
    ];
    // Загрузка страницы безобидна, а эти ключи отправляют данные. Регистр у них важен.
    const SENDS: [&str; 8] = [
        "-d",
        "-F",
        "-T",
        "-X",
        "--data",
        "--form",
        "--json",
        "--upload-file",
    ];
    let sends = |word: &str| word == "--request" || SENDS.iter().any(|key| word.starts_with(key));
    if command.contains("curl") && command.split_whitespace().any(sends) {
        return true;
    }
    let folded = command.to_lowercase();
    let words: Vec<&str> = folded
        .split(|sign: char| {
            sign.is_whitespace()
                || matches!(
                    sign,
                    '"' | '\'' | ';' | '|' | '&' | '(' | ')' | '`' | '=' | '/' | '\\'
                )
        })
        .map(|word| word.strip_suffix(".exe").unwrap_or(word))
        .filter(|word| !word.is_empty())
        .collect();
    STEPS.iter().any(|step| {
        let mut rest = words.iter();
        step.iter().all(|part| rest.any(|word| word == part))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen() -> Context {
        Context {
            connections: ["claude_ai_Buffer", "shop"].map(str::to_owned).to_vec(),
            ..Context::default()
        }
    }

    #[test]
    fn only_chosen_connections_work_and_reading_removes_permanent_consent() {
        for access in ["read", "auto", "autopilot"] {
            assert_eq!(
                asked(access, "mcp__claude_ai_Gmail__search_threads", ""),
                Some("deny")
            );
            let step = json!({ "tool_name": "mcp__claude_ai_Polygram_MCP__get_workspace" });
            let context = Context {
                connections: vec!["claude_ai_Polygram_MCP".to_owned()],
                ..chosen()
            };
            assert_eq!(
                decide(&[access.to_owned()], &step, &context).map(|(answer, _)| answer),
                Some("deny"),
                "чужая карта"
            );
        }
        assert_eq!(asked("autopilot", "Bash", "git push"), None);
        let decide = |tool: &str, command: &str, access: &str| {
            let step = json!({ "tool_use_id": "t1", "tool_name": tool, "tool_input": { "command": command } });
            let context = Context {
                has_read: true,
                rules: vec!["command git push".to_owned()],
                ..chosen()
            };
            decide(&[access.to_owned()], &step, &context).map(|(decision, _)| decision)
        };
        assert_eq!(decide("Bash", "git push", "auto"), Some("defer"));
        assert_eq!(
            decide("mcp__claude_ai_Buffer__create_post", "", "auto"),
            Some("defer")
        );
        assert_eq!(decide("Bash", "cargo test", "auto"), None);
        assert_eq!(decide("Read", "", "auto"), None);
        assert_eq!(decide("Bash", "git push", "autopilot"), None);
        assert_eq!(
            decide("mcp__claude_ai_Buffer__create_post", "", "autopilot"),
            None
        );
    }

    fn asked(access: &str, tool: &str, command: &str) -> Option<&'static str> {
        let step =
            json!({ "tool_use_id": "t1", "tool_name": tool, "tool_input": { "command": command } });
        decide(&[access.to_owned()], &step, &chosen()).map(|(decision, _)| decision)
    }

    #[test]
    fn important_steps_wait_for_the_person() {
        for command in [
            "git push origin main",
            "git -C C:/dev push",
            "gh release create v1",
            "npm publish",
            "curl -d @a https://x",
            "bash -c 'git push'",
        ] {
            assert_eq!(asked("auto", "Bash", command), Some("defer"), "{command}");
        }
        for command in [
            "cargo test",
            "git commit -m x",
            "curl -fsSL https://x",
            "npm run build",
        ] {
            assert_eq!(asked("auto", "Bash", command), None, "{command}");
        }
        // Доступ к файлам не даёт команд: каждую разрешает человек, кроме безобидных.
        assert_eq!(asked("edit", "Bash", "cargo test"), Some("defer"));
        assert_eq!(asked("edit", "Bash", "echo x > a.txt"), Some("defer"));
        assert_eq!(asked("edit", "Bash", "git status && ls -la"), None);
        assert_eq!(asked("read", "Bash", "cargo test"), None);
    }

    #[test]
    fn posts_wait_and_statistics_are_read_at_once() {
        for access in ["read", "edit", "auto"] {
            assert_eq!(
                asked(access, "mcp__claude_ai_Buffer__create_post", ""),
                Some("defer")
            );
            assert_eq!(
                asked(access, "mcp__claude_ai_Buffer__get_post", ""),
                Some("allow")
            );
            assert_eq!(
                asked(access, "mcp__shop__get_and_delete", ""),
                Some("defer")
            );
            assert_eq!(asked(access, "mcp__polygram__send_message", ""), None);
        }
    }

    #[test]
    fn a_single_tool_opens_only_itself_and_the_helper_only_reads() {
        let asked = |access: &str, tool: &str, connections: &[&str]| {
            let step = json!({ "tool_use_id": "t1", "tool_name": tool });
            let connections = connections.iter().map(|name| (*name).to_owned()).collect();
            decide(
                &[access.to_owned()],
                &step,
                &Context {
                    connections,
                    ..Context::default()
                },
            )
            .map(|(answer, _)| answer)
        };
        let one = ["claude_ai_Buffer__list_posts"];
        assert_eq!(
            asked("auto", "mcp__claude_ai_Buffer__list_posts", &one),
            Some("allow")
        );
        for tool in [
            "mcp__claude_ai_Buffer__delete_post",
            "mcp__claude_ai_Buffer__list_posts_all",
            "mcp__claude_ai_Gmail__list_posts",
        ] {
            assert_eq!(asked("autopilot", tool, &one), Some("deny"), "{tool}");
        }
        assert_eq!(
            asked("helper", "mcp__shop__get_price", &["shop"]),
            Some("allow")
        );
        assert_eq!(
            asked("helper", "mcp__shop__create_order", &["shop"]),
            Some("deny")
        );
        assert_eq!(asked("helper", "Bash", &["shop"]), None);
        assert!(reads("meetings-list_events") && reads("event_types-get_event_type"));
        for tool in [
            "meetings-cancel_event",
            "create-list",
            "subscribe-list",
            "delete-get_event",
            "get-and-delete",
        ] {
            assert!(!reads(tool), "{tool}");
        }
    }

    #[test]
    fn the_browser_is_read_at_once_and_every_press_waits() {
        let asked = |tool: &str, input: JsonValue, chosen: bool, access: &str| {
            let step = json!({ "tool_use_id": "t1", "tool_name": format!("mcp__{CHROME}__{tool}"), "tool_input": input });
            let connections = if chosen {
                vec![CHROME.to_owned()]
            } else {
                Vec::new()
            };
            // Разрешённое однажды нажатие не разрешает следующие: страница могла его подсказать.
            let rules = vec![format!("tool mcp__{CHROME}__computer")];
            decide(
                &[access.to_owned()],
                &step,
                &Context {
                    connections,
                    rules,
                    has_read: true,
                    ..Context::default()
                },
            )
            .map(|(answer, _)| answer)
        };
        for tool in ["navigate", "read_page", "get_page_text", "tabs_context_mcp"] {
            assert_eq!(
                asked(tool, json!({}), true, "edit"),
                Some("allow"),
                "{tool}"
            );
            assert_eq!(
                asked(tool, json!({}), false, "edit"),
                Some("deny"),
                "без выбора человека браузера нет"
            );
        }
        assert_eq!(
            asked("computer", json!({ "action": "screenshot" }), true, "auto"),
            Some("allow")
        );
        for (tool, input) in [
            ("computer", json!({ "action": "left_click" })),
            ("form_input", json!({})),
            ("javascript_tool", json!({})),
            ("read_network_requests", json!({})),
        ] {
            assert_eq!(
                asked(tool, input.clone(), true, "auto"),
                Some("defer"),
                "{tool}"
            );
            assert_eq!(asked(tool, input, true, "autopilot"), None, "{tool}");
        }
        assert_eq!(
            asked("computer", json!({ "action": "type" }), false, "autopilot"),
            Some("deny")
        );
    }

    #[test]
    fn the_answer_covers_only_its_own_step() {
        let step = |id: &str| json!({ "tool_use_id": id, "tool_name": "Bash", "tool_input": { "command": "git push" } });
        let with = |words: &str, rule: &str| Context {
            words: words.to_owned(),
            rules: vec![rule.to_owned()],
            ..chosen()
        };
        let arguments = |answer: &str| ["auto", "t1", answer].map(str::to_owned);
        assert_eq!(
            decide(&arguments("allow"), &step("t1"), &chosen())
                .unwrap()
                .0,
            "allow"
        );
        assert_eq!(
            decide(
                &arguments("allow"),
                &step("t2"),
                &with("", "command git pull")
            )
            .unwrap()
            .0,
            "defer"
        );
        let (decision, reason) =
            decide(&arguments("deny"), &step("t1"), &with("Сначала тесты", "")).unwrap();
        assert!(decision == "deny" && reason.contains("Сначала тесты"));
        assert_eq!(
            decide(
                &arguments("allow"),
                &step("t2"),
                &with("", "command git push")
            )
            .unwrap()
            .0,
            "allow"
        );
        let mut helper = step("t2");
        helper["agent_id"] = json!("a1");
        assert_eq!(
            decide(&arguments("allow"), &helper, &chosen()).unwrap().0,
            "deny"
        );
    }
}

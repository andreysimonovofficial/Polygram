//! Команда запуска: программа, аргументы и правило чтения.

use super::*;

/// Правило, которое открывает агенту ровно этот файл или папку: `C:\\План.docx` → `Read(//c/План.docx)`.
pub(super) fn read_rule(path: &str) -> Option<String> {
    let (disk, rest) = path.split_once(":\\")?;
    let disk = disk
        .chars()
        .next()
        .filter(|sign| disk.len() == 1 && sign.is_ascii_alphabetic())?
        .to_ascii_lowercase();
    let mut name = String::new();
    for sign in rest.replace('\\', "/").trim_end_matches('/').chars() {
        if "[]()*?!".contains(sign) {
            name.push('\\');
        }
        name.push(sign);
    }
    if name.is_empty() || name.contains("..") {
        return None;
    }
    let inside = if Path::new(path).is_dir() { "/**" } else { "" };
    Some(format!("Read(//{disk}/{name}{inside})"))
}

pub(in super::super) fn arguments(request: &Request, start: &Start, rules: &Path) -> Vec<String> {
    let mut arguments: Vec<String> = [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        // Важный шаг останавливает своя проверка, остальное вне выбранного доступа отклоняется.
        "--permission-prompts",
        "none",
        "--permission-mode",
        if request.autopilot {
            "bypassPermissions"
        } else {
            request.access.mode()
        },
        // Описание узла меняется, поэтому прежний системный текст не повторяется.
        "--system-prompt-snapshot",
        "off",
        // Долгий разговор сжимается раньше, чем станет медленным и дорогим.
        "--autocompact",
        "200k",
        "--append-system-prompt-file",
    ]
    .map(str::to_owned)
    .to_vec();
    arguments.push(rules.to_string_lossy().into_owned());
    let helper = request.target_id == AGENT_ROOT_ID;
    let access = if helper {
        "helper"
    } else if request.autopilot {
        "autopilot"
    } else {
        request.access.code()
    };
    let mut check = vec!["--ask-first".to_owned(), access.to_owned()];
    if let Some(decision) = &request.decision {
        check.extend([
            decision.step.clone(),
            if decision.allow { "allow" } else { "deny" }.to_owned(),
        ]);
    }
    let hook =
        json!({ "type": "command", "command": agent::bridge_path(), "args": check, "timeout": 60 });
    let hooks = json!({ "PreToolUse": [{ "matcher": "Bash|PowerShell|Monitor|Read|Grep|NotebookRead|WebFetch|WebSearch|Agent|Task|mcp__.*", "hooks": [hook] }] });
    let mut skills: serde_json::Map<_, _> = NAME_ONLY
        .iter()
        .map(|name| ((*name).to_owned(), json!("name-only")))
        .collect();
    skills.extend(
        request
            .skills_off
            .iter()
            .map(|name| (name.clone(), json!("off"))),
    );
    let readable: Vec<String> = std::iter::once(SHARED_RESULTS.to_owned())
        .chain(request.attached.iter().filter_map(|path| read_rule(path)))
        .collect();
    arguments.extend([
        "--settings".to_owned(),
        json!({ "hooks": hooks, "permissions": { "allow": readable }, "skillOverrides": skills })
            .to_string(),
    ]);
    if let Some(budget) = request.budget {
        arguments.extend(["--max-budget-usd".to_owned(), argument(budget)]);
    }
    if connections::with_chrome(&request.connections) {
        arguments.push("--chrome".to_owned());
    }
    if !connections::with_services(&request.connections) {
        // Личные подключения человека агенту не достаются. Выбранные проверяет та же проверка шага.
        arguments.push("--strict-mcp-config".to_owned());
    }
    if request.map {
        // Комната агента: удаление в ней всё равно подтверждает человек.
        // «Только читать» ничего не меняет, но видит комнату и передаёт задачи.
        let tools = match request.access {
            ClaudeAccess::Read if request.from_user && !request.autopilot => {
                "mcp__polygram__get_workspace,mcp__polygram__find_notes,mcp__polygram__read_note,mcp__polygram__send_message,mcp__polygram__remember,mcp__polygram__save_skill,mcp__polygram__set_description"
            }
            ClaudeAccess::Read if !request.autopilot => "mcp__polygram__get_workspace,mcp__polygram__find_notes,mcp__polygram__read_note,mcp__polygram__send_message,mcp__polygram__remember,mcp__polygram__save_skill",
            _ => "mcp__polygram",
        };
        arguments.extend([
            "--mcp-config".to_owned(),
            json!({ "mcpServers": { "polygram": agent::local_server(&request.target_id, request.hop, &request.chat_session) } }).to_string(),
            "--allowedTools".to_owned(),
            tools.to_owned(),
        ]);
    }
    let mut denied = Vec::new();
    if request.map && !request.from_user {
        // Чужая задача не меняет правила, по которым агент живёт.
        denied.push("mcp__polygram__set_description");
    }
    if helper {
        // Помощник Поли сам никому не пишет: его ответ вернётся к ней.
        denied.extend([
            "mcp__polygram__send_message",
            "mcp__polygram__remember",
            "mcp__polygram__save_skill",
        ]);
        arguments.extend(["--allowedTools".to_owned(), "WebSearch".to_owned()]);
    }
    if request.alone {
        denied.extend(["Task", "Agent"]);
    }
    if !denied.is_empty() {
        arguments.extend(["--disallowedTools".to_owned(), denied.join(",")]);
    }
    match start {
        Start::Continue(session) => arguments.extend(["--resume".to_owned(), session.clone()]),
        // Исходная сессия остаётся нетронутой: ветка получает собственный номер.
        Start::Branch(step) => arguments.extend([
            "--resume".to_owned(),
            step.session.clone(),
            "--resume-session-at".to_owned(),
            step.message.clone(),
            "--fork-session".to_owned(),
        ]),
        Start::New => {}
    }
    arguments
}

/// Программа Claude Code: сама по себе или внутри пакета npm.
pub(in super::super) fn program() -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".local/bin"));
    let npm = std::env::var_os("APPDATA").map(|data| PathBuf::from(data).join("npm"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(home)
        .chain(npm)
        .filter(|directory| directory.is_absolute())
        .flat_map(|directory| {
            [
                directory.join("claude.exe"),
                directory.join("node_modules/@anthropic-ai/claude-code/bin/claude.exe"),
            ]
        })
        .find(|program| program.is_file())
        .ok_or_else(|| MISSING.to_owned())
}

//! Один запуск Claude Code: команда, чтение потока событий и остановка.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{json, Value as JsonValue};

use super::{approval::Step, connect::own_account, connections, default_folder, link::Remote, ClaudeAccess, Request, Start};
use crate::app::spending::{argument, from_dollars, REACHED};
use crate::app::{id::unique_id, mcp::agent, paths, sidebar::model::AGENT_ROOT_ID, usage::Usage};

/// С этими словами ответ об ошибке получает кнопку «Подключить».
pub(super) const CONNECT: &str = "разделе «Настройки → Аккаунты»";
const MISSING: &str =
    "Claude Code на этом компьютере не найден. Как установить, написано в разделе «Настройки → Аккаунты».";
pub(super) const NO_KEY: &str =
    "Ключ API не сохранён. Добавьте его в разделе «Настройки → Аккаунты» или выберите там подписку.";

/// Claude Code удаляет старые сессии сам. Polygram начинает заново и передаёт переписку текстом.
pub(super) const LOST: &str = "Сессия Claude Code не найдена.";
/// Работа оборвалась не по своей вине: Polygram один раз продолжает её сам.
pub(super) const INTERRUPTED: &str = "работа прервана";

/// Первая версия Claude Code, где Polygram может остановить важный шаг.
const OLDEST: [u32; 3] = [2, 1, 139];
/// Переменная среды Windows не вмещает больше.
const MAX_WORDS: usize = 20_000;
const OLD: &str = "Claude Code устарел и не умеет ждать разрешения на важный шаг. Обновите его командой claude update.";

/// Сессии, которые сейчас ведёт этот компьютер: одну нельзя продолжать двумя запусками сразу,
/// даже если второй попросил другой компьютер.
static ACTIVE: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

struct Lock(String);

impl Lock {
    fn take(session: &str) -> Option<Self> {
        let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
        active.insert(session.to_owned()).then(|| Self(session.to_owned()))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        ACTIVE.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.0);
    }
}

pub(super) fn in_use(start: &Start) -> bool {
    match start {
        Start::Continue(session) => ACTIVE.lock().unwrap_or_else(PoisonError::into_inner).contains(session),
        _ => false,
    }
}

/// Навыки приложений Claude и самого Claude Code. Их длинные описания занимали треть начала
/// каждой сессии. Названия остаются, и навык по-прежнему можно вызвать.
const NAME_ONLY: [&str; 24] = [
    "android-widget-builder", "iphone-widget-builder", "built-in-browser", "chrome-browser", "computer-use", "docs",
    "consolidate-memory", "explain-usage", "setup-claude", "update-config", "keybindings-help", "fewer-permission-prompts",
    "claude-approvals", "eval-builder", "plugin-authoring", "claude-api", "loop", "schedule", "init", "run", "simplify",
    "code-review", "security-review", "ship",
];

/// Папки у узлов свои, но готовый файл соседа агент прочитать может.
const SHARED_RESULTS: &str = "Read(~/Polygram/Проекты/**)";

/// Сколько подписки израсходовано и когда она обновится.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlanLimit {
    pub(crate) percent: u8,
    pub(crate) resets: i64,
}

impl PlanLimit {
    /// Claude Code предупреждает, только когда предел близко.
    fn read(info: &JsonValue) -> Option<Self> {
        let used = info["utilization"].as_f64().filter(|_| info["status"] != "allowed")?;
        Some(Self { percent: (used * 100.0).round() as u8, resets: info["resetsAt"].as_i64()? })
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Event {
    /// Номер сессии известен с первого события: после обрыва работа продолжится в ней.
    Session(String),
    Activity(String),
    /// Агент записал файл.
    Wrote(String),
    /// Написанная часть ответа. Новый абзац работы заменяет прежний: итогом станет последний.
    Text { fresh: bool, text: String },
    /// Очередной ответ модели: от него можно начать ветку.
    Message(String),
    /// Итог сессии вместе с прежними запусками и токены только этого запуска.
    Spent { total: Usage, own: Usage },
    /// Работа идёт по подписке, а не за деньги.
    Plan(bool),
    /// Очередной ответ модели: пока работа идёт, расход примерный.
    Live(String, Usage),
    /// Claude Code сжал разговор: переданное раньше состояние узла могло пропасть.
    Compacted,
    /// Подписка подходит к пределу.
    Limit(PlanLimit),
    Finished {
        result: Result<String, String>,
        session: String,
        /// Важный шаг, который ждёт разрешения человека.
        asked: Option<Step>,
    },
}

pub(super) struct Run {
    pub(super) request: Request,
    pub(super) activity: String,
    pub(super) partial: String,
    pub(super) last_message: String,
    pub(super) total: Usage,
    pub(super) own: Usage,
    pub(super) plan: bool,
    pub(super) live: Usage,
    live_message: String,
    /// Сессия Claude Code, от которой начат запуск.
    pub(super) resumed: Option<String>,
    /// Отпечаток состояния узла, переданного этому запуску.
    pub(super) seen_state: String,
    pub(super) compacted: bool,
    pub(super) session: String,
    lock: Option<Lock>,
    worker: Worker,
    events: Receiver<Event>,
}

/// Где работает Claude Code.
enum Worker {
    /// Программа и временный файл с правилами агента.
    Here(Child, PathBuf),
    /// Признак остановки: поток связи передаст её серверу.
    Server(Arc<AtomicBool>),
}

impl Run {
    /// Поручает работу Claude Code на сервере. Без `start` работа там уже идёт: остаётся ждать ответ.
    pub(super) fn on_server(request: Request, start: Option<Start>, remote: Remote) -> Self {
        let (sender, events) = channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let (asked, flag) = (request.clone(), stopped.clone());
        std::thread::spawn(move || remote.work(&asked, start.as_ref(), &flag, &sender));
        Self {
            request,
            activity: "думает".to_owned(),
            partial: String::new(),
            last_message: String::new(),
            total: Usage::default(),
            own: Usage::default(),
            plan: false,
            live: Usage::default(),
            live_message: String::new(),
            resumed: None,
            seen_state: String::new(),
            compacted: false,
            session: String::new(),
            lock: None,
            worker: Worker::Server(stopped),
            events,
        }
    }

    pub(super) fn start(request: Request, start: &Start, key: Option<&str>) -> Result<Self, String> {
        let lock = match start {
            Start::Continue(session) => Some(Lock::take(session).ok_or("В этой сессии уже идёт работа.")?),
            _ => None,
        };
        let bridge = agent::bridge_path();
        if !cfg!(test) && !bridge.is_file() {
            return Err("Не хватает файла Polygram, который останавливает важные шаги. Переустановите Polygram.".to_owned());
        }
        let mut command = paths::hidden_command(&program()?.to_string_lossy());
        if let Some(decision) = &request.decision {
            command.env("POLYGRAM_ANSWER", decision.words.chars().take(MAX_WORDS).collect::<String>());
        }
        if !request.allowed.is_empty() {
            command.env("POLYGRAM_ALLOWED", json!(request.allowed).to_string());
        }
        let chosen = connections::given(&request.connections);
        if !chosen.is_empty() {
            command.env("POLYGRAM_CONNECTIONS", json!(chosen).to_string());
        }
        // Командная строка Windows ограничена, а Описание бывает длинным.
        let rules = std::env::temp_dir().join(format!("{}.txt", unique_id("polygram-agent")));
        std::fs::write(&rules, &request.system).map_err(|error| format!("Правила агента не записаны: {error}"))?;
        // В обычной папке работают все агенты: общая память Claude Code смешала бы их заметки.
        if default_folder().is_ok_and(|folder| Path::new(&folder) == Path::new(&request.folder)) {
            command.env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
        }
        command
            .args(arguments(&request, start, &rules))
            .current_dir(&request.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        own_account(&mut command, key);
        let mut child = command.spawn().map_err(|error| {
            let _ = std::fs::remove_file(&rules);
            format!("Claude Code не запустился: {error}")
        })?;
        let (sender, events) = channel();
        let (input, output, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let prompt = request.prompt.clone();
        std::thread::spawn(move || {
            if let Some(mut input) = input {
                let _ = input.write_all(prompt.as_bytes());
            }
        });
        // Ошибки читаются отдельно, иначе заполненный канал остановил бы программу.
        let errors = std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(errors) = errors {
                let _ = BufReader::new(errors).take(4000).read_to_string(&mut text);
            }
            text
        });
        std::thread::spawn(move || {
            let mut finished = None;
            for line in output.into_iter().flat_map(|output| BufReader::new(output).lines()) {
                let Ok(line) = line else { break };
                for event in parse(&line) {
                    // Остановленный шаг и ответ после него приходят двумя итогами подряд: верен последний.
                    if matches!(event, Event::Finished { asked: Some(_), .. }) {
                        finished = Some(event);
                        continue;
                    }
                    let last = matches!(event, Event::Finished { .. });
                    if sender.send(event).is_err() || last {
                        return;
                    }
                }
            }
            let _ = sender.send(finished.unwrap_or_else(|| Event::Finished {
                result: Err(explain(errors.join().unwrap_or_default().trim())),
                session: String::new(),
                asked: None,
            }));
        });
        Ok(Self {
            request,
            activity: "думает".to_owned(),
            partial: String::new(),
            last_message: String::new(),
            total: Usage::default(),
            own: Usage::default(),
            plan: false,
            live: Usage::default(),
            live_message: String::new(),
            resumed: None,
            seen_state: String::new(),
            compacted: false,
            session: String::new(),
            lock,
            worker: Worker::Here(child, rules),
            events,
        })
    }

    pub(super) fn poll(&mut self) -> Option<Event> {
        let event = match self.events.try_recv() {
            Ok(event) => event,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Event::Finished {
                result: Err(explain("")),
                session: String::new(),
                asked: None,
            },
        };
        match &event {
            Event::Activity(activity) => self.activity.clone_from(activity),
            Event::Wrote(path) => {
                if !self.request.written.contains(path) {
                    self.request.written.push(path.clone());
                }
            }
            Event::Session(session) => {
                self.session.clone_from(session);
                if self.lock.is_none() && matches!(self.worker, Worker::Here(..)) {
                    self.lock = Lock::take(session);
                }
            }
            Event::Text { fresh, text } => {
                if *fresh {
                    self.partial.clear();
                }
                self.partial.push_str(text);
            }
            Event::Message(id) => self.last_message.clone_from(id),
            // Итогов бывает два подряд, и каждый называет всю сумму.
            Event::Spent { total, own } => (self.total, self.own) = (*total, *own),
            Event::Plan(plan) => self.plan = *plan,
            Event::Live(message, usage) => {
                // Один ответ приходит частями с одним и тем же расходом.
                if self.live_message != *message {
                    self.live_message.clone_from(message);
                    self.live.add(*usage);
                }
            }
            Event::Compacted => {
                self.seen_state.clear();
                self.compacted = true;
            }
            Event::Limit(_) => {}
            Event::Finished { .. } => {}
        }
        Some(event)
    }
}

#[cfg(test)]
impl Run {
    pub(super) fn idle(request: Request) -> Self {
        let (request_id, events) = (String::new(), channel().1);
        Self {
            request,
            activity: String::new(),
            partial: String::new(),
            last_message: String::new(),
            total: Usage::default(),
            own: Usage::default(),
            plan: false,
            live: Usage::default(),
            live_message: String::new(),
            resumed: None,
            seen_state: request_id.clone(),
            compacted: false,
            session: request_id,
            lock: None,
            worker: Worker::Server(Arc::default()),
            events,
        }
    }
}

impl Run {
    /// Человек остановил работу. Без этого серверная работа идёт дальше.
    pub(super) fn cancel(self) {
        if let Worker::Server(stopped) = &self.worker {
            stopped.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        match &mut self.worker {
            Worker::Here(child, rules) => {
                stop(child);
                let _ = std::fs::remove_file(rules);
            }
            // Окно закрылось, а работа на сервере продолжается: ответ заберут после запуска.
            Worker::Server(_) => {}
        }
    }
}

/// Останавливает Claude Code вместе с командами, которые он запустил.
pub(super) fn stop(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let stopped = paths::hidden_command("taskkill")
        .args(["/PID", &child.id().to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if stopped.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
}

/// Правило, которое открывает агенту ровно этот файл или папку: `C:\\План.docx` → `Read(//c/План.docx)`.
fn read_rule(path: &str) -> Option<String> {
    let (disk, rest) = path.split_once(":\\")?;
    let disk = disk.chars().next().filter(|sign| disk.len() == 1 && sign.is_ascii_alphabetic())?.to_ascii_lowercase();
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

pub(super) fn arguments(request: &Request, start: &Start, rules: &Path) -> Vec<String> {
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
        if request.autopilot { "bypassPermissions" } else { request.access.mode() },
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
    let access = if helper { "helper" } else if request.autopilot { "autopilot" } else { request.access.code() };
    let mut check = vec!["--ask-first".to_owned(), access.to_owned()];
    if let Some(decision) = &request.decision {
        check.extend([decision.step.clone(), if decision.allow { "allow" } else { "deny" }.to_owned()]);
    }
    let hook = json!({ "type": "command", "command": agent::bridge_path(), "args": check, "timeout": 60 });
    let hooks = json!({ "PreToolUse": [{ "matcher": "Bash|PowerShell|Monitor|Read|Grep|NotebookRead|WebFetch|WebSearch|Agent|Task|mcp__.*", "hooks": [hook] }] });
    let mut skills: serde_json::Map<_, _> = NAME_ONLY.iter().map(|name| ((*name).to_owned(), json!("name-only"))).collect();
    skills.extend(request.skills_off.iter().map(|name| (name.clone(), json!("off"))));
    let readable: Vec<String> = std::iter::once(SHARED_RESULTS.to_owned()).chain(request.attached.iter().filter_map(|path| read_rule(path))).collect();
    arguments.extend(["--settings".to_owned(), json!({ "hooks": hooks, "permissions": { "allow": readable }, "skillOverrides": skills }).to_string()]);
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
        denied.extend(["mcp__polygram__send_message", "mcp__polygram__remember", "mcp__polygram__save_skill"]);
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
pub(super) fn program() -> Result<PathBuf, String> {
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

/// Одна строка потока `stream-json`. Незнакомые события пропускаются.
pub(super) fn parse(line: &str) -> Vec<Event> {
    let Ok(event) = serde_json::from_str::<JsonValue>(line) else {
        return Vec::new();
    };
    let text = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
    match event["type"].as_str() {
        Some("system") if event["subtype"] == "init" => {
            let version = text("claude_code_version");
            let numbers: Vec<u32> = version.split('.').filter_map(|part| part.parse().ok()).collect();
            if !version.is_empty() && numbers.as_slice() < OLDEST.as_slice() {
                return vec![Event::Finished { result: Err(OLD.to_owned()), session: String::new(), asked: None }];
            }
            vec![Event::Session(text("session_id")), Event::Plan(event["apiKeySource"] == "none")]
        }
        Some("system") if event["subtype"] == "compact_boundary" => vec![Event::Compacted],
        // Помощники внутри Claude Code отвечают ему, а не чату.
        Some("assistant") if event["parent_tool_use_id"].is_null() => {
            let answer = &event["message"];
            let mut events = vec![Event::Message(text("uuid"))];
            if let Some(id) = answer["id"].as_str() {
                events.push(Event::Live(id.to_owned(), Usage::of_answer(&answer["usage"])));
            }
            for block in event["message"]["content"].as_array().into_iter().flatten() {
                if block["type"] == "tool_use" {
                    let name = block["name"].as_str().unwrap_or_default();
                    events.push(Event::Activity(activity(name).to_owned()));
                    if let Some(path) = block["input"]["file_path"].as_str().filter(|_| name == "Write") {
                        events.push(Event::Wrote(path.to_owned()));
                    }
                }
            }
            events
        }
        Some("rate_limit_event") => PlanLimit::read(&event["rate_limit_info"]).map(Event::Limit).into_iter().collect(),
        Some("stream_event") if event["parent_tool_use_id"].is_null() => {
            let step = &event["event"];
            let written = |fresh, text: &JsonValue| {
                vec![Event::Text { fresh, text: text.as_str().unwrap_or_default().to_owned() }]
            };
            if step["type"] == "content_block_start" && step["content_block"]["type"] == "text" {
                written(true, &step["content_block"]["text"])
            } else if step["delta"]["type"] == "text_delta" {
                written(false, &step["delta"]["text"])
            } else {
                Vec::new()
            }
        }
        Some("result") => {
            let answer = text("result");
            let failed = event["is_error"].as_bool().unwrap_or(false)
                || event["subtype"].as_str() != Some("success");
            let result = if failed {
                let errors = event["errors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(JsonValue::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                if event["subtype"] == "error_max_budget_usd" {
                    Err(REACHED.to_owned())
                } else {
                    Err(explain(if answer.is_empty() { &errors } else { &answer }))
                }
            } else if answer.trim().is_empty() {
                Ok("Готово.".to_owned())
            } else {
                Ok(answer)
            };
            let spent = event["total_cost_usd"].as_f64().map(|cost| Event::Spent {
                total: Usage { cost: from_dollars(cost), ..Usage::of_models(&event["modelUsage"]) },
                own: Usage::of_answer(&event["usage"]),
            });
            let finished = Event::Finished {
                result,
                session: text("session_id"),
                asked: Step::from_json(&event["deferred_tool_use"]),
            };
            spent.into_iter().chain([finished]).collect()
        }
        _ => Vec::new(),
    }
}

fn activity(tool: &str) -> &'static str {
    match tool {
        "Read" | "Glob" | "Grep" => "читает файлы",
        "Edit" | "Write" | "NotebookEdit" => "правит файлы",
        "Bash" | "PowerShell" => "выполняет команду",
        "WebSearch" | "WebFetch" => "ищет в интернете",
        "Agent" | "Task" => "поручает часть работы помощнику",
        name if name.starts_with("mcp__polygram") => "работает с картой",
        _ => "работает",
    }
}

/// Частые причины простыми словами; остальное показывается как есть.
fn explain(error: &str) -> String {
    let folded = error.to_lowercase();
    if folded.contains("credit balance") {
        "На балансе ключа API нет средств. Пополните его или войдите по подписке в разделе «Настройки → Аккаунты»."
            .to_owned()
    } else if folded.contains("invalid api key") || folded.contains("invalid x-api-key") {
        "Ключ API не подошёл. Проверьте его в разделе «Настройки → Аккаунты».".to_owned()
    } else if folded.contains("/login") || folded.contains("not logged in") {
        "Claude Code не вошёл в аккаунт. Как войти, написано в разделе «Настройки → Аккаунты».".to_owned()
    } else if folded.contains("no conversation found") {
        LOST.to_owned()
    } else if error.is_empty() {
        "Claude Code завершился без ответа.".to_owned()
    } else {
        format!("Claude Code: {error}")
    }
}

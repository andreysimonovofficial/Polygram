//! Один запуск Claude Code: команда, чтение потока событий и остановка.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{json, Value as JsonValue};

use super::{
    approval::Step, connect::own_account, connections, default_folder, link::Remote, ClaudeAccess,
    Request, Start,
};
use crate::app::spending::{argument, from_dollars, REACHED};
use crate::app::{id::unique_id, mcp::agent, paths, sidebar::model::AGENT_ROOT_ID, usage::Usage};

mod events;
pub(crate) use events::*;
mod codex;
mod command;
pub(super) use command::*;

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
        active
            .insert(session.to_owned())
            .then(|| Self(session.to_owned()))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        ACTIVE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
    }
}

pub(super) fn in_use(start: &Start) -> bool {
    match start {
        Start::Continue(session) => ACTIVE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(session),
        _ => false,
    }
}

/// Навыки приложений Claude и самого Claude Code. Их длинные описания занимали треть начала
/// каждой сессии. Названия остаются, и навык по-прежнему можно вызвать.
const NAME_ONLY: [&str; 24] = [
    "android-widget-builder",
    "iphone-widget-builder",
    "built-in-browser",
    "chrome-browser",
    "computer-use",
    "docs",
    "consolidate-memory",
    "explain-usage",
    "setup-claude",
    "update-config",
    "keybindings-help",
    "fewer-permission-prompts",
    "claude-approvals",
    "eval-builder",
    "plugin-authoring",
    "claude-api",
    "loop",
    "schedule",
    "init",
    "run",
    "simplify",
    "code-review",
    "security-review",
    "ship",
];

/// Папки у узлов свои, но готовый файл соседа агент прочитать может.
const SHARED_RESULTS: &str = "Read(~/Polygram/Проекты/**)";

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

    pub(super) fn start(
        request: Request,
        start: &Start,
        key: Option<&str>,
    ) -> Result<Self, String> {
        let lock = match start {
            Start::Continue(session) => {
                Some(Lock::take(session).ok_or("В этой сессии уже идёт работа.")?)
            }
            _ => None,
        };
        let bridge = agent::bridge_path();
        if !cfg!(test) && !bridge.is_file() {
            return Err("Не хватает файла Polygram, который останавливает важные шаги. Переустановите Polygram.".to_owned());
        }
        let executable = if request.codex {
            codex::program()?
        } else {
            program()?
        };
        let mut command = paths::hidden_command(&executable.to_string_lossy());
        if let Some(decision) = &request.decision {
            command.env(
                "POLYGRAM_ANSWER",
                decision.words.chars().take(MAX_WORDS).collect::<String>(),
            );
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
        std::fs::write(&rules, &request.system)
            .map_err(|error| format!("Правила агента не записаны: {error}"))?;
        // В обычной папке работают все агенты: общая память Claude Code смешала бы их заметки.
        if default_folder().is_ok_and(|folder| Path::new(&folder) == Path::new(&request.folder)) {
            command.env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
        }
        let arguments = if request.codex {
            codex::arguments(&request, start)
        } else {
            arguments(&request, start, &rules)
        };
        command
            .args(arguments)
            .current_dir(&request.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if !request.codex {
            own_account(&mut command, key);
        }
        let mut child = command.spawn().map_err(|error| {
            let _ = std::fs::remove_file(&rules);
            format!("Claude Code не запустился: {error}")
        })?;
        let (sender, events) = channel();
        let (input, output, errors) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let prompt = if request.codex {
            format!(
                "ПРАВИЛА И КОНТЕКСТ УЗЛА:\n{}\n\nЗАДАЧА:\n{}",
                request.system, request.prompt
            )
        } else {
            request.prompt.clone()
        };
        let codex = request.codex;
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
            for line in output
                .into_iter()
                .flat_map(|output| BufReader::new(output).lines())
            {
                let Ok(line) = line else { break };
                for event in if codex {
                    codex::parse(&line)
                } else {
                    parse(&line)
                } {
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
        let mut event = match self.events.try_recv() {
            Ok(event) => event,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Event::Finished {
                result: Err(explain("")),
                session: String::new(),
                asked: None,
            },
        };
        if let Event::Finished { session, .. } = &mut event {
            if session.is_empty() {
                session.clone_from(&self.session);
            }
        }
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

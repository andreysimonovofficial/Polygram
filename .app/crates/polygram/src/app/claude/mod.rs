//! Чат Отдела или Процесса, на который отвечает Claude Code на этом компьютере.
//!
//! Решение описано в `docs/DECISIONS/ADR-013-claude-code-chats.md`.

mod approval;
mod connect;
mod connections;
mod link;
mod news;
mod run;
mod settings;
mod tool_names;
mod tools;

use std::collections::VecDeque;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::sidebar::model::{SidebarTarget, AGENT_ROOT_ID};
use super::sidebar::sessions::SessionStatus;
use super::sidebar::state::{ChatAction, ChatActionKind, ChatWidget, MessageRole, SidebarMessage};
use super::usage::Usage;
use super::{persistence, PolygramApp};
use approval::Decision;
pub(crate) use run::PlanLimit;
use run::{Event, Run};
mod ask_web;
pub use approval::Approval;
pub(crate) use approval::{render_autopilot, ASKED};
pub(crate) use ask_web::{ask_web, installed};
pub(crate) use connect::{render as render_executor, render_key};
pub(crate) use connections::words as plugin_words;
pub(crate) use link::{
    render_account, render_confirmation as render_device_link, render_devices, render_drive,
    render_internet_backups,
};
pub(crate) use settings::render as render_settings;
pub(crate) use tools::{show as show_tools, ToolsView, Toolset};

mod request;
pub use request::*;
mod folders;
use folders::*;
mod turns;

/// Каждый Claude Code — отдельная программа, поэтому одновременно работают немногие.
const MAX_RUNS: usize = 3;
const MAX_FILES: usize = 60;

/// Что Claude Code разрешено делать по сообщению пользователя.
/// Порядок важен: каждый следующий доступ шире предыдущего.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeAccess {
    #[default]
    Read,
    Edit,
    Auto,
}

impl ClaudeAccess {
    const ALL: [Self; 3] = [Self::Read, Self::Edit, Self::Auto];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Read => "Только читать",
            Self::Edit => "Читать и править файлы в папке",
            Self::Auto => "Править файлы и выполнять команды",
        }
    }

    /// Этот же доступ для проверки важных шагов.
    fn code(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Edit => "edit",
            Self::Auto => "auto",
        }
    }

    fn mode(self) -> &'static str {
        match self {
            Self::Read => "dontAsk",
            Self::Edit => "acceptEdits",
            Self::Auto => "auto",
        }
    }
}

/// Связь одного чата с Claude Code.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct ClaudeLink {
    pub enabled: bool,
    /// Исполнитель поручений этого узла. Старые карты продолжают использовать Claude Code.
    pub executor: Executor,
    pub folder: String,
    /// Папка на сервере: она живёт отдельно от папки этого компьютера.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub server_folder: String,
    pub access: ClaudeAccess,
    /// Полный доступ без вопросов. Включает его только человек, на детей он не переходит.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub autopilot: bool,
    /// Шаги, которые человек разрешил этому узлу навсегда.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
    /// Плагины Claude, выданные этому узлу: целиком или «плагин__инструмент». Остальными агент не пользуется.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<String>,
    /// Навыки Claude, выключенные у этого узла: новый навык доступен сразу.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills_off: Vec<String>,
    /// Предел расходов узла и всех внутри него на день, в миллионных долях доллара.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_limit: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Executor {
    /// Claude Code.
    #[default]
    Claude,
    /// Codex CLI, авторизованный через ChatGPT.
    Codex,
}

impl Executor {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }
}

impl ClaudeLink {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Default)]
pub struct ClaudeState {
    runs: Vec<Run>,
    queue: VecDeque<Request>,
    connect: connect::Connect,
    connections: connections::Connections,
    tool_names: tool_names::ToolNames,
    links: link::ClaudeLinks,
    /// Подписка подходит к пределу; после обновления предупреждение гаснет.
    plan_limit: Option<PlanLimit>,
    /// Узел, для которого человек включает автопилот.
    ask_autopilot: Option<String>,
    /// Сессия и шаг, который будет разрешён вместе с автопилотом.
    autopilot_step: Option<(String, String)>,
}

impl ClaudeState {
    /// Идёт работа агента. Задача, которая ждёт сервер, обновлению не мешает: она сохраняется.
    pub fn working(&self) -> bool {
        let ready = self.links.ready();
        !self.runs.is_empty()
            || self.queue.iter().any(|request| !request.server || ready)
            || self.links.working()
    }

    pub(crate) fn link_lost(&self) -> bool {
        self.links.lost()
    }

    pub(crate) fn plan_limit(&self) -> Option<PlanLimit> {
        self.plan_limit
            .filter(|limit| limit.resets > chrono::Local::now().timestamp())
    }

    /// Расход ещё не законченного ответа.
    pub(crate) fn live_usage(&self, target_id: &str, session: &str) -> Usage {
        self.runs
            .iter()
            .find(|run| run.request.in_session(target_id, session))
            .map(|run| run.live)
            .unwrap_or_default()
    }

    pub(crate) fn has_key(&self) -> bool {
        self.connect.has_key
    }

    pub fn refresh_login(&mut self) {
        self.connect.show();
    }

    /// Проверки не запускают настоящий Claude Code.
    #[cfg(test)]
    pub(crate) fn executor_for_tests(&mut self, ready: bool) {
        self.connect.login_for_tests(ready);
    }

    pub fn refresh_devices(&mut self) {
        self.links.show();
    }

    /// Введённый, но не сохранённый ключ или код не остаётся в закрытом окне.
    pub fn forget_typed_secrets(&mut self) {
        self.connect.key_input.clear();
    }

    /// Незаконченные работы. Они переживают перезапуск Polygram.
    pub fn unfinished(&self) -> Vec<Request> {
        self.runs
            .iter()
            .map(|run| Request {
                started: true,
                ..run.request.clone()
            })
            .chain(self.queue.iter().cloned())
            .collect()
    }

    pub fn restore_unfinished(&mut self, requests: Vec<Request>) {
        self.queue = requests.into();
    }

    fn run_of(&self, target_id: &str, chat_session: &str) -> Option<&Run> {
        self.runs
            .iter()
            .find(|run| run.request.in_session(target_id, chat_session))
    }

    /// Задача этой сессии ждёт, пока сервер сможет её принять.
    pub fn waits_for_server(&self, target_id: &str, chat_session: &str) -> bool {
        !self.links.ready()
            && self.run_of(target_id, chat_session).is_none()
            && self.queue.iter().any(|request| {
                request.server && !request.started && request.in_session(target_id, chat_session)
            })
    }

    /// Часть ответа, которую Claude Code уже написал в этой сессии.
    pub fn partial_answer(&self, target_id: &str, chat_session: &str) -> Option<&str> {
        self.run_of(target_id, chat_session)
            .map(|run| run.partial.trim())
            .filter(|text| !text.is_empty())
    }

    /// Строка о текущей работе; `None`, если сессия ничего не ждёт.
    pub fn activity(&self, target_id: &str, chat_session: &str) -> Option<String> {
        if self.waits_for_server(target_id, chat_session) {
            return Some(self.links.why_waiting().to_owned());
        }
        let running = self
            .run_of(target_id, chat_session)
            .map(|run| format!("Агент {}…", run.activity));
        running.or_else(|| {
            let request = self
                .queue
                .iter()
                .find(|request| request.in_session(target_id, chat_session))?;
            let text = if request.started {
                "ждёт связи с сервером, работа там продолжается…"
            } else {
                "ждёт очереди…"
            };
            Some(format!("Агент {text}"))
        })
    }
}

#[cfg(test)]
mod tests;

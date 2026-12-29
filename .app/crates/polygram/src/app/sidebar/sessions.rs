//! Сессии внутри чата. Сообщения и звонки продолжают открытую сессию, новую человек начинает
//! кнопкой. Работа без человека (задача от другого узла, производственный шаг) идёт
//! в собственной сессии.
//!
//! Сообщения чата хранятся прежней плоской лентой, а каждое сообщение ссылается
//! на свою сессию. Поэтому память агента о прошлых циклах не меняется.
//! Решение описано в `docs/DECISIONS/ADR-007-chat-sessions.md`.


use chrono::Local;
use serde::{Deserialize, Serialize};

use super::{
    model::AGENT_ROOT_ID,
    state::{
        ChatWidget, MessageRole, SidebarMessage, SidebarSnapshot, SidebarState,
    },
};
use crate::app::{claude::{Approval, ClaudeStep}, id::unique_id, usage::{SessionUsage, Usage}};

const TITLE_LIMIT: usize = 60;
/// Сколько прошлых работ видит агент и сколько знаков ответа каждой.
const LAST_WORKS: usize = 7;
const WORK_ANSWER: usize = 200;
const TIME_FORMAT: &str = "%d.%m.%Y %H:%M";
pub const LEGACY_TITLE: &str = "История до сессий";
/// Название сессии Поли до первого сообщения пользователя.
pub const NEW_TITLE: &str = "Новая сессия";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Running,
    AwaitingHuman,
    Done,
    Error,
}

impl SessionStatus {
    pub fn is_open(self) -> bool {
        matches!(self, Self::Running | Self::AwaitingHuman)
    }
}

/// Кто начал цикл.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionInitiator {
    User,
    Voice,
    Node {
        name: String,
    },
    /// Процесс начал сам или по кнопке «Запустить»; прежде так назывались шаги кристаллов.
    Production,
    /// Реплики узла в Совещании.
    Meeting {
        name: String,
    },
    /// Отдел сам выполняет свой Процесс; какой именно, хранит `source`.
    Work { name: String },
    /// Сложное дело, которое Поли отдала своему помощнику на Claude; из какого разговора, хранит `source`.
    Helper,
    /// Служебные уведомления вне цикла.
    System,
    /// Переписка, существовавшая до появления сессий.
    Legacy,
}

impl SessionInitiator {
    pub fn title(&self) -> String {
        match self {
            Self::User => "Вы".to_owned(),
            Self::Voice => "Вы, голосом".to_owned(),
            Self::Node { name } => format!("Узел «{name}»"),
            Self::Meeting { name } => format!("Совещание «{name}»"),
            Self::Work { name } => format!("Процесс «{name}»"),
            Self::Production => "Готовый Запрос".to_owned(),
            Self::Helper => "Поли".to_owned(),
            Self::System => "Система".to_owned(),
            Self::Legacy => "Прежняя переписка".to_owned(),
        }
    }
}

/// Сессия другого чата, из которой пришла задача.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionLink {
    pub target_id: String,
    pub session_id: String,
}

/// Ответ на задачу другого узла.
pub struct Answer {
    pub text: String,
    pub event_id: String,
    pub widgets: Vec<ChatWidget>,
    pub hop: u8,
}

/// Процесс, который Отдел выполняет сам.
pub struct Work {
    pub name: String,
    /// Описание и показатели Процесса: в сессии они нужны один раз.
    pub brief: String,
    pub text: String,
    pub event_id: String,
    pub widgets: Vec<ChatWidget>,
    pub hop: u8,
}

/// Так начинается `event_id` возвращённого ответа.
pub const ANSWER: &str = "answer:";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ChatSession {
    pub id: String,
    /// Номер в чате. Хранится, потому что продолженная сессия Поли меняет место в списке.
    #[serde(default)]
    pub number: u32,
    pub title: String,
    pub initiator: SessionInitiator,
    pub status: SessionStatus,
    #[serde(default)]
    pub started: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<String>,
    /// Запрос к модели или `run_id` производства, который завершит сессию.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle_id: Option<String>,
    /// Запросы к модели без ответа: в сессии Поли их может быть несколько.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_cycles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SessionLink>,
    /// Сообщение, от которого начата ветка: более поздние варианты в её историю не входят.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Последний шаг Claude Code: следующее сообщение этой сессии продолжит его.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude: Option<ClaudeStep>,
    /// Сколько токенов ушло на ответы; `None` — счёта ещё нет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<SessionUsage>,
    /// Отпечаток состояния узла, которое Claude Code уже видел: без изменений оно не повторяется.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub seen_state: String,
    /// Важный шаг, который ждёт кнопки «Разрешить».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<Box<Approval>>,
    /// Задачу дал внешний помощник: без сообщения человека агент здесь только читает.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside: bool,
    #[serde(default)]
    pub archived: bool,
    /// Возвращена из архива вручную: автоматически больше не архивируется.
    #[serde(default)]
    pub keep: bool,
    /// Другой компьютер аккаунта, на котором идёт сессия; пусто — этот.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device: String,
}

impl ChatSession {
    pub fn label(&self) -> String {
        format!("Сессия {}", self.number)
    }

    /// Сессия Процесса, которую Отдел выполняет сам.
    pub fn own_work(&self) -> Option<&SessionLink> {
        self.source.as_ref().filter(|_| matches!(self.initiator, SessionInitiator::Work { .. }))
    }

    /// Поручение помощнику Поли: лежит в её чате отдельно от разговора с человеком.
    pub fn of_helper(&self) -> bool {
        matches!(self.initiator, SessionInitiator::Helper)
    }

    /// Идёт рядом с разговором человека и его не заслоняет.
    fn is_apart(&self) -> bool {
        self.of_meeting() || self.of_helper()
    }

    pub fn of_meeting(&self) -> bool {
        matches!(self.initiator, SessionInitiator::Meeting { .. })
    }
}

pub(in crate::app) fn now_label() -> String {
    Local::now().format(TIME_FORMAT).to_string()
}

fn session_title(text: &str, widgets: &[ChatWidget]) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return widgets
            .iter()
            .find_map(|widget| match widget {
                ChatWidget::Image { title, .. }
                | ChatWidget::Comparison { title, .. }
                | ChatWidget::Note { title, .. }
                | ChatWidget::File { title, .. } => Some(title.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "Без названия".to_owned());
    }
    if words.chars().count() <= TITLE_LIMIT {
        return words;
    }
    let mut title: String = words.chars().take(TITLE_LIMIT).collect();
    title.truncate(title.trim_end().len());
    title.push('…');
    title
}

impl SidebarState {
    pub fn chat_sessions(&self, target_id: &str) -> &[ChatSession] {
        self.sessions.get(target_id).map_or(&[], Vec::as_slice)
    }

    pub fn session(&self, target_id: &str, session_id: &str) -> Option<&ChatSession> {
        self.chat_sessions(target_id)
            .iter()
            .find(|session| session.id == session_id)
    }

    /// Открытая сессия чата: выбранная человеком или самая новая.
    pub fn shown_session(&self, target_id: &str) -> Option<&ChatSession> {
        self.viewed_sessions
            .get(target_id)
            .and_then(|id| self.session(target_id, id))
            .or_else(|| self.last_talk(target_id))
    }

    /// Самая новая сессия чата. Реплики Совещания разговор человека с узлом не заслоняют.
    fn last_talk(&self, target_id: &str) -> Option<&ChatSession> {
        let sessions = self.chat_sessions(target_id);
        sessions.iter().rfind(|session| !session.is_apart()).or(sessions.last())
    }

    /// Сессия участника Совещания: прежняя продолжается, при первом слове начинается новая.
    pub fn meeting_session(&mut self, target_id: &str, known: &str, topic: &str) -> String {
        if let Some(session) = self.session_mut(target_id, known) {
            session.status = SessionStatus::Running;
            session.finished = None;
            session.archived = false;
            return known.to_owned();
        }
        let initiator = SessionInitiator::Meeting { name: topic.to_owned() };
        self.push_session(target_id, initiator, format!("Совещание: {topic}"), SessionStatus::Running)
    }

    /// Вопрос узлу от Polygram в известной сессии.
    pub fn ask_in_session(&mut self, target_id: &str, session_id: &str, from: &str, text: String, event_id: String) {
        let mut message = SidebarMessage::new(MessageRole::User, text, session_id);
        message.event_id = Some(event_id);
        message.source_id = Some(from.to_owned());
        self.push_message(target_id, message);
    }

    /// Открывает сессию; самая новая открывается в режиме слежения за новыми циклами.
    pub fn view_session(&mut self, target_id: &str, session_id: &str) {
        let newest = self
            .chat_sessions(target_id)
            .last()
            .is_some_and(|session| session.id == session_id && !session.is_apart());
        if newest {
            self.viewed_sessions.remove(target_id);
        } else {
            self.viewed_sessions
                .insert(target_id.to_owned(), session_id.to_owned());
        }
        self.session_list_open = false;
        self.session_query.clear();
    }

    /// Возвращает сессию из архива навсегда: ничего не удаляется.
    pub fn restore_session(&mut self, target_id: &str, session_id: &str) {
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.archived = false;
            session.keep = true;
        }
    }

    /// Работы узла без разговоров с человеком: дата, задача, исход и начало ответа.
    pub fn last_works(&self, target_id: &str, except: Option<&str>) -> Vec<String> {
        let messages = self.chats.get(target_id).map_or(&[][..], Vec::as_slice);
        self.chat_sessions(target_id)
            .iter()
            .rev()
            .filter(|session| matches!(session.initiator, SessionInitiator::Node { .. } | SessionInitiator::Work { .. } | SessionInitiator::Production))
            .filter(|session| except != Some(&session.id))
            .take(LAST_WORKS)
            .map(|session| {
                let outcome = match session.status {
                    SessionStatus::Running => "идёт",
                    SessionStatus::AwaitingHuman => "ждёт человека",
                    SessionStatus::Done => "готово",
                    SessionStatus::Error => "ошибка",
                };
                let answer = messages
                    .iter()
                    .rfind(|message| message.role == MessageRole::Agent && message.session_id.as_deref() == Some(&session.id))
                    .map(|message| message.text.split_whitespace().collect::<Vec<_>>().join(" "))
                    .unwrap_or_default();
                let answer: String = answer.chars().take(WORK_ANSWER).collect();
                format!("{} «{}», {outcome}. {answer}", session.started, session.title)
            })
            .collect()
    }

    pub fn set_seen_state(&mut self, target_id: &str, session_id: &str, state: String) {
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.seen_state = state;
        }
    }

    pub fn set_claude_step(&mut self, target_id: &str, session_id: &str, step: ClaudeStep) {
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.claude = Some(step);
        }
    }

    /// Прибавляет расход ответа. `known` — сколько ответов этого счёта уже записано: лишние старше счётчика.
    pub fn add_usage(&mut self, target_id: &str, session_id: &str, usage: Usage, plan: bool, about: bool, known: usize) {
        if usage.tokens() == 0 {
            return;
        }
        let partial = self.answers(target_id, session_id) > known;
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.usage.get_or_insert_with(|| SessionUsage { partial, ..Default::default() }).add(usage, plan, about);
        }
    }

    pub fn answers(&self, target_id: &str, session_id: &str) -> usize {
        self.chats.get(target_id).into_iter().flatten().filter(|message| message.role == MessageRole::Agent && message.session_id.as_deref() == Some(session_id)).count()
    }

    /// Записывает или снимает вопрос человеку и возвращает прежний.
    pub fn set_approval(&mut self, target_id: &str, session_id: &str, approval: Option<Approval>) -> Option<Approval> {
        let session = self.session_mut(target_id, session_id)?;
        std::mem::replace(&mut session.approval, approval.map(Box::new)).map(|approval| *approval)
    }

    pub fn reopen_session(&mut self, target_id: &str, session_id: &str) {
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.status = SessionStatus::Running;
            session.finished = None;
            session.archived = false;
        }
    }

    /// Остановленная работа идёт дальше.
    pub fn resume_session(&mut self, target_id: &str, session_id: &str, cycle_id: &str) {
        self.reopen_session(target_id, session_id);
        self.bind_cycle(target_id, session_id, cycle_id);
    }

    /// На вопрос ответили: вместо кнопок остаётся ответ.
    pub fn answer_widgets(&mut self, target_id: &str, event_id: &str, answer: &str) {
        let messages = self.chats.get_mut(target_id).into_iter().flatten();
        for message in messages.filter(|message| message.event_id.as_deref() == Some(event_id)) {
            message.widgets = vec![ChatWidget::Status { text: answer.to_owned() }];
        }
    }

    pub fn mark_outside(&mut self, target_id: &str, session_id: &str) {
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.outside = true;
        }
    }

    /// Claude Code больше не знает эту сессию: её шаги нельзя ни продолжить, ни взять в ветку.
    pub fn forget_claude_session(&mut self, target_id: &str, lost: &str) {
        let forget = |step: &mut Option<ClaudeStep>| {
            if step.as_ref().is_some_and(|step| step.session == lost) {
                *step = None;
            }
        };
        for session in self.sessions.get_mut(target_id).into_iter().flatten() {
            forget(&mut session.claude);
        }
        for message in self.chats.get_mut(target_id).into_iter().flatten() {
            forget(&mut message.claude);
        }
    }

    fn session_mut(&mut self, target_id: &str, session_id: &str) -> Option<&mut ChatSession> {
        self.sessions
            .get_mut(target_id)?
            .iter_mut()
            .find(|session| session.id == session_id)
    }

    pub fn start_poly_session(&mut self) {
        self.start_session(AGENT_ROOT_ID);
    }

    /// Пользователь вручную начинает новую сессию; пустая используется повторно.
    pub fn start_session(&mut self, target_id: &str) {
        if self.empty_session(target_id).is_none() {
            self.push_session(
                target_id,
                SessionInitiator::User,
                NEW_TITLE.to_owned(),
                SessionStatus::Done,
            );
        }
        self.viewed_sessions.remove(target_id);
        self.session_list_open = false;
        self.session_query.clear();
    }

    /// Последняя сессия чата, если в ней ещё нет сообщений.
    fn empty_session(&self, target_id: &str) -> Option<String> {
        let session = self.chat_sessions(target_id).last()?;
        let used = self.chats.get(target_id).is_some_and(|messages| {
            messages
                .iter()
                .any(|message| message.session_id.as_deref() == Some(&session.id))
        });
        (!used).then(|| session.id.clone())
    }

    /// Ответ исполнителя приходит в ту сессию, из которой он получил задачу.
    pub fn append_answer(&mut self, link: &SessionLink, source_id: &str, source_name: &str, answer: Answer) -> bool {
        let known = self.is_empty_or_known(&link.target_id, &answer.text, &answer.event_id, &answer.widgets);
        let human = self.node_entity(&link.target_id).is_person();
        let Some(session) = self.session_mut(&link.target_id, &link.session_id).filter(|_| !known) else {
            return false;
        };
        session.archived = false;
        if !human {
            session.status = SessionStatus::Running;
            session.finished = None;
        }
        let mut message = SidebarMessage::new(MessageRole::User, answer.text, &link.session_id);
        message.event_id = Some(answer.event_id);
        message.widgets = answer.widgets;
        message.source_id = Some(source_id.to_owned());
        message.source_name = Some(source_name.to_owned());
        message.hop = answer.hop;
        self.push_message(&link.target_id, message);
        true
    }

    /// Дело помощнику Поли: своя сессия в её чате.
    pub fn append_helper_task(&mut self, link: SessionLink, task: &str, event_id: String) -> String {
        let session_id = self.push_session(AGENT_ROOT_ID, SessionInitiator::Helper, session_title(task, &[]), SessionStatus::Running);
        if let Some(session) = self.session_mut(AGENT_ROOT_ID, &session_id) {
            session.source = Some(link);
        }
        self.ask_in_session(AGENT_ROOT_ID, &session_id, AGENT_ROOT_ID, task.to_owned(), event_id);
        session_id
    }

    /// Отдел берётся за свой Процесс. Та же работа и следующий связанный Процесс продолжают прежнюю сессию,
    /// новый круг начинается с чистой.
    pub fn append_work(&mut self, target_id: &str, link: SessionLink, producers: &[String], work: Work) -> String {
        let messages = self.chats.get(target_id).map_or(&[][..], Vec::as_slice);
        let served = |session: &str| {
            messages.iter().any(|message| message.session_id.as_deref() == Some(session) && message.source_id.as_deref() == Some(&link.target_id))
        };
        let works = || self.chat_sessions(target_id).iter().rev().filter_map(|session| Some((session, session.own_work()?)));
        let same = works().find(|(_, own)| **own == link).map(|(session, _)| session.id.clone());
        let known = same.is_some();
        let chain = || {
            works().next().filter(|(session, own)| !session.status.is_open() && producers.contains(&own.target_id) && !served(&session.id)).map(|(session, _)| session.id.clone())
        };
        let session_id = match same.or_else(chain) {
            Some(id) => {
                self.reopen_session(target_id, &id);
                id
            }
            None => self.push_session(target_id, SessionInitiator::Work { name: work.name.clone() }, session_title(&work.name, &[]), SessionStatus::Running),
        };
        let human = self.node_entity(target_id).is_person();
        let source_id = link.target_id.clone();
        if let Some(session) = self.session_mut(target_id, &session_id) {
            session.source = Some(link);
            if human {
                session.status = SessionStatus::AwaitingHuman;
            }
        }
        let text = if known { work.text } else { format!("{}\n{}", work.brief, work.text) };
        let mut message = SidebarMessage::new(MessageRole::User, text, &session_id);
        message.event_id = Some(work.event_id);
        message.widgets = work.widgets;
        message.source_id = Some(source_id);
        message.source_name = Some(work.name);
        message.hop = work.hop;
        self.push_message(target_id, message);
        session_id
    }

    /// Сколько ответов подряд агент разобрал без человека.
    pub fn answers_in_a_row(&self, link: &SessionLink) -> usize {
        let messages = self.chats.get(&link.target_id).map_or(&[][..], Vec::as_slice);
        messages
            .iter()
            .rev()
            .filter(|message| message.session_id.as_deref() == Some(&link.session_id) && message.role == MessageRole::User)
            .take_while(|message| message.event_id.as_deref().is_some_and(|id| id.starts_with(ANSWER)))
            .count()
    }

    /// Сообщение пользователя продолжает открытую сессию Поли и делает её текущей
    /// (последней в списке). Сообщения сотрудников и уведомления попадают в текущую.
    fn continue_poly_session(
        &mut self,
        initiator: SessionInitiator,
        text: &str,
        widgets: &[ChatWidget],
    ) -> String {
        if self.chat_sessions(AGENT_ROOT_ID).is_empty() {
            self.start_poly_session();
        }
        let from_user = matches!(initiator, SessionInitiator::User | SessionInitiator::Voice);
        let shown = if from_user {
            self.conversation_session(AGENT_ROOT_ID)
        } else {
            self.last_talk(AGENT_ROOT_ID).filter(|session| !session.is_apart()).map(|session| session.id.clone())
        };
        let id = shown.unwrap_or_else(|| {
            // Поли говорила только на Совещаниях.
            self.start_poly_session();
            self.chat_sessions(AGENT_ROOT_ID).last().map(|session| session.id.clone()).unwrap_or_default()
        });
        self.make_current(AGENT_ROOT_ID, &id, from_user.then_some(initiator), text, widgets);
        if from_user {
            self.viewed_sessions.remove(AGENT_ROOT_ID);
            self.session_list_open = false;
        }
        id
    }

    /// Ставит сессию последней в списке; новое сообщение человека возвращает её в работу.
    fn make_current(
        &mut self,
        target_id: &str,
        session_id: &str,
        from: Option<SessionInitiator>,
        text: &str,
        widgets: &[ChatWidget],
    ) {
        let Some(sessions) = self.sessions.get_mut(target_id) else {
            return;
        };
        let Some(index) = sessions.iter().position(|session| session.id == session_id) else {
            return;
        };
        let mut session = sessions.remove(index);
        session.archived = false;
        if let Some(initiator) = from {
            session.status = SessionStatus::Running;
            session.finished = None;
            if session.title == NEW_TITLE {
                session.title = session_title(text, widgets);
                session.initiator = initiator;
                session.started = now_label();
            }
        }
        sessions.push(session);
    }

    /// Разговор, который продолжит сообщение или звонок человека: открытый на экране. Уведомления
    /// разговором не считаются.
    pub fn conversation_session(&self, target_id: &str) -> Option<String> {
        let shown = self.shown_session(target_id)?;
        let session = match shown.initiator {
            SessionInitiator::System | SessionInitiator::Meeting { .. } | SessionInitiator::Helper => self.chat_sessions(target_id).iter().rev().find(|session| {
                session.initiator != SessionInitiator::System && !session.is_apart()
            })?,
            _ => shown,
        };
        Some(session.id.clone())
    }

    /// Звонок начинается приветствием собеседника, поэтому название сессии
    /// появляется позже — по первым словам человека.
    pub(super) fn name_new_session(&mut self, target_id: &str, session_id: &str, text: &str) {
        if let Some(session) = self.session_mut(target_id, session_id) {
            if session.title == NEW_TITLE {
                session.title = session_title(text, &[]);
            }
        }
    }

    /// Начинает новую сессию от готового ответа. Исходная сессия не меняется.
    pub fn begin_branch(&mut self, target_id: &str, step_event_id: &str, text: &str) -> bool {
        let source = self
            .session_of_event(target_id, step_event_id)
            .map(|session_id| SessionLink {
                target_id: target_id.to_owned(),
                session_id,
            });
        let Some(source) = source else {
            return false;
        };
        self.start_session(target_id);
        let event_id = unique_id("branch");
        self.append_message_once(
            target_id,
            super::state::MessageRole::User,
            text.to_owned(),
            event_id.clone(),
        );
        let Some(id) = self.session_of_event(target_id, &event_id) else {
            return false;
        };
        if let Some(session) = self.session_mut(target_id, &id) {
            session.source = Some(source);
            session.branch = Some(step_event_id.to_owned());
        }
        true
    }

    /// Сессия для входящего сообщения. Человек продолжает открытый разговор с агентом,
    /// остальное начинает новую сессию. У Поли сессия одна для всех.
    pub(super) fn begin_session(
        &mut self,
        target_id: &str,
        initiator: SessionInitiator,
        text: &str,
        widgets: &[ChatWidget],
    ) -> String {
        if target_id == AGENT_ROOT_ID {
            return self.continue_poly_session(initiator, text, widgets);
        }
        let human = self.node_entity(target_id).is_person();
        let status = match initiator {
            SessionInitiator::System => SessionStatus::Done,
            SessionInitiator::User | SessionInitiator::Node { .. } if human => {
                SessionStatus::AwaitingHuman
            }
            _ => SessionStatus::Running,
        };
        if !matches!(initiator, SessionInitiator::User | SessionInitiator::Voice) {
            return self.push_session(target_id, initiator, session_title(text, widgets), status);
        }
        let continued = if human { None } else { self.conversation_session(target_id) };
        let id = match continued {
            Some(id) => {
                self.make_current(target_id, &id, Some(initiator), text, widgets);
                id
            }
            None => self.push_session(target_id, initiator, session_title(text, widgets), status),
        };
        // Задача от другого узла не уводит человека из его разговора.
        if human {
            self.viewed_sessions.remove(target_id);
        } else {
            self.viewed_sessions.insert(target_id.to_owned(), id.clone());
        }
        self.session_list_open = false;
        id
    }

    fn push_session(
        &mut self,
        target_id: &str,
        initiator: SessionInitiator,
        title: String,
        status: SessionStatus,
    ) -> String {
        let id = unique_id("session");
        let now = now_label();
        let sessions = self.sessions.entry(target_id.to_owned()).or_default();
        sessions.push(ChatSession {
            id: id.clone(),
            number: last_number(sessions) + 1,
            title,
            initiator,
            status,
            finished: (!status.is_open()).then(|| now.clone()),
            started: now,
            cycle_id: None,
            open_cycles: Vec::new(),
            source: None,
            branch: None,
            claude: None,
            usage: None,
            seen_state: String::new(),
            approval: None,
            outside: false,
            archived: false,
            keep: false,
            device: String::new(),
        });
        id
    }

    /// Последняя работа, которую Процесс начал сам или по кнопке.
    pub fn last_start(&self, target_id: &str) -> Option<&ChatSession> {
        self.chat_sessions(target_id).iter().rev().find(|session| session.initiator == SessionInitiator::Production)
    }

    /// Состояние начатой Процессом работы, пока она не закончена.
    pub fn running_start(&self, target_id: &str) -> Option<SessionStatus> {
        self.chat_sessions(target_id)
            .iter()
            .find(|session| session.initiator == SessionInitiator::Production && session.status.is_open())
            .map(|session| session.status)
    }

    /// Идущий запрос узла к модели: очередь общая, поэтому работает самый ранний.
    pub fn running_request_session(&self, target_id: &str) -> Option<String> {
        self.chat_sessions(target_id)
            .iter()
            .find(|session| {
                session.status == SessionStatus::Running
                    && session.cycle_id.is_some()
                    && !session.of_helper()
            })
            .map(|session| session.id.clone())
    }

    pub fn session_by_cycle(&self, target_id: &str, cycle_id: &str) -> Option<String> {
        self.chat_sessions(target_id)
            .iter()
            .rev()
            .find(|session| {
                session.cycle_id.as_deref() == Some(cycle_id)
                    || session.open_cycles.iter().any(|id| id == cycle_id)
            })
            .map(|session| session.id.clone())
    }

    /// Сессия сообщения с данным `event_id`.
    pub fn session_of_event(&self, target_id: &str, event_id: &str) -> Option<String> {
        self.chats
            .get(target_id)?
            .iter()
            .rev()
            .find(|message| message.event_id.as_deref() == Some(event_id))?
            .session_id
            .clone()
    }

    pub fn bind_cycle(&mut self, target_id: &str, session_id: &str, cycle_id: &str) {
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.cycle_id = Some(cycle_id.to_owned());
            if !session.open_cycles.iter().any(|id| id == cycle_id) {
                session.open_cycles.push(cycle_id.to_owned());
            }
        }
    }

    /// Запрос к модели получил ответ или ошибку.
    pub fn close_cycle(&mut self, target_id: &str, session_id: &str, cycle_id: &str) {
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.open_cycles.retain(|id| id != cycle_id);
        }
    }

    /// Ссылка на исходную сессию; у долгой сессии Поли единственного источника нет.
    pub fn link_session(&mut self, target_id: &str, session_id: &str, source: SessionLink) {
        if target_id == AGENT_ROOT_ID {
            return;
        }
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.source = Some(source);
        }
    }

    /// Завершает цикл и убирает в архив успешно законченные сессии, начатые раньше него.
    pub fn finish_session(&mut self, target_id: &str, session_id: &str, status: SessionStatus) {
        let Some(sessions) = self.sessions.get_mut(target_id) else {
            return;
        };
        let Some(index) = sessions.iter().position(|session| session.id == session_id) else {
            return;
        };
        sessions[index].status = status;
        sessions[index].finished = Some(now_label());
        if sessions[index].of_meeting() {
            return;
        }
        let shown = self.viewed_sessions.get(target_id);
        for session in &mut sessions[..index] {
            if session.status == SessionStatus::Done && !session.keep && shown != Some(&session.id) {
                session.archived = true;
            }
        }
    }

    /// Куда попадает уведомление без явной сессии: в идущий цикл или в служебную сессию.
    pub(super) fn notice_session(&mut self, target_id: &str, text: &str) -> String {
        let running = self.running_request_session(target_id).or_else(|| {
            self.chat_sessions(target_id)
                .iter()
                .find(|session| session.status == SessionStatus::Running)
                .map(|session| session.id.clone())
        });
        if let Some(id) = running {
            return id;
        }
        if let Some(last) = self
            .sessions
            .get_mut(target_id)
            .and_then(|sessions| sessions.last_mut())
            .filter(|session| session.initiator == SessionInitiator::System && !session.archived)
        {
            last.finished = Some(now_label());
            return last.id.clone();
        }
        self.begin_session(target_id, SessionInitiator::System, text, &[])
    }

    /// Добавляет ответ агента в известную сессию ровно один раз и завершает её.
    pub fn complete_session(
        &mut self,
        target_id: &str,
        session_id: &str,
        text: String,
        event_id: String,
        widgets: Vec<ChatWidget>,
        status: SessionStatus,
    ) -> bool {
        let inserted = self.append_to_session(target_id, session_id, text, event_id, widgets);
        // Пустой ответ тоже завершает цикл; повторное событие уже закрытую сессию не меняет.
        let open = self
            .session(target_id, session_id)
            .is_some_and(|session| session.status.is_open());
        // Пока в сессии Поли есть запрос без ответа, она остаётся в процессе.
        let answered = self
            .session(target_id, session_id)
            .is_some_and(|session| session.open_cycles.is_empty());
        if answered && (inserted || open) {
            self.finish_session(target_id, session_id, status);
        }
        inserted || open
    }

    /// Добавляет сообщение агента в конкретную сессию, не завершая её.
    pub fn append_to_session(
        &mut self,
        target_id: &str,
        session_id: &str,
        text: String,
        event_id: String,
        widgets: Vec<ChatWidget>,
    ) -> bool {
        if self.is_empty_or_known(target_id, &text, &event_id, &widgets) {
            return false;
        }
        let mut message = SidebarMessage::new(MessageRole::Agent, text, session_id);
        message.event_id = Some(event_id);
        message.widgets = widgets;
        self.push_message(target_id, message);
        true
    }

    /// Ответ человека закрывает открытую ожидающую сессию, иначе самую раннюю из них.
    pub fn awaiting_session(&self, target_id: &str) -> Option<String> {
        if !self.node_entity(target_id).is_person() {
            return None;
        }
        self.shown_session(target_id)
            .filter(|session| session.status == SessionStatus::AwaitingHuman)
            .or_else(|| {
                self.chat_sessions(target_id)
                    .iter()
                    .find(|session| session.status == SessionStatus::AwaitingHuman)
            })
            .map(|session| session.id.clone())
    }

    /// Убирает неудавшееся сообщение и служебную сессию, если она осталась пустой.
    pub fn remove_message(&mut self, target_id: &str, event_id: &str) {
        let session_id = self.session_of_event(target_id, event_id);
        let Some(messages) = self.chats.get_mut(target_id) else {
            return;
        };
        messages.retain(|message| message.event_id.as_deref() != Some(event_id));
        let used = messages
            .iter()
            .any(|message| message.session_id == session_id);
        if let (false, Some(id), Some(sessions)) =
            (used, session_id, self.sessions.get_mut(target_id))
        {
            // Сессию Поли создаёт пользователь, поэтому пустой она не удаляется.
            sessions.retain(|session| target_id == AGENT_ROOT_ID || session.id != id);
        }
    }

    /// Собирает прежние сообщения без сессии в архивную «Историю до сессий».
    pub(super) fn migrate_legacy_messages(&mut self) -> bool {
        let targets: Vec<String> = self
            .chats
            .iter()
            .filter(|(_, messages)| has_unassigned(messages))
            .map(|(id, _)| id.clone())
            .collect();
        for target_id in &targets {
            let human =
                target_id != AGENT_ROOT_ID && self.node_entity(target_id).is_person();
            let id = format!("legacy-{target_id}");
            let mut waiting = false;
            if let Some(messages) = self.chats.get_mut(target_id) {
                for message in messages
                    .iter_mut()
                    .filter(|message| message.session_id.is_none())
                {
                    message.session_id = Some(id.clone());
                    waiting = human && message.role == MessageRole::User;
                }
            }
            if self.session(target_id, &id).is_none() {
                self.sessions.entry(target_id.clone()).or_default().insert(
                    0,
                    ChatSession {
                        id,
                        number: 0,
                        title: LEGACY_TITLE.to_owned(),
                        initiator: SessionInitiator::Legacy,
                        // Неотвеченный вопрос человеку не должен потеряться в архиве.
                        status: if waiting {
                            SessionStatus::AwaitingHuman
                        } else {
                            SessionStatus::Done
                        },
                        started: String::new(),
                        finished: None,
                        cycle_id: None,
                        open_cycles: Vec::new(),
                        source: None,
            branch: None,
            claude: None,
            usage: None,
            seen_state: String::new(),
            approval: None,
            outside: false,
                        archived: !waiting,
                        keep: false,
                        device: String::new(),
                    },
                );
            }
        }
        !targets.is_empty()
    }

    /// Нумерует сессии из файлов, где номеров ещё не было.
    pub(super) fn number_sessions(&mut self) {
        for sessions in self.sessions.values_mut() {
            let mut last = last_number(sessions);
            for session in sessions.iter_mut().filter(|session| session.number == 0) {
                last += 1;
                session.number = last;
            }
        }
    }

    /// После перезапуска запросы к моделям не продолжаются, кроме тех, что ждут в `waiting`.
    pub fn interrupt_running_sessions(&mut self, waiting: &[String]) -> bool {
        // Процесс ждёт свой Отдел, а работа Отдела продолжится сама или после ответа человека.
        let handed: Vec<SessionLink> = self
            .sessions
            .values()
            .flatten()
            .filter(|session| session.status == SessionStatus::AwaitingHuman || waiting.contains(&session.id))
            .filter_map(|session| session.own_work().cloned())
            .collect();
        let interrupted: Vec<(String, String)> = self
            .sessions
            .iter()
            .flat_map(|(target_id, sessions)| {
                sessions
                    .iter()
                    .filter(|session| {
                        session.status == SessionStatus::Running
                            && session.device.is_empty()
                            && !waiting.contains(&session.id)
                            && !handed.iter().any(|link| link.target_id == **target_id && link.session_id == session.id)
                    })
                    .map(|session| (target_id.clone(), session.id.clone()))
            })
            .collect();
        for (target_id, session_id) in &interrupted {
            if let Some(session) = self.session_mut(target_id, session_id) {
                session.open_cycles.clear();
            }
            self.complete_session(
                target_id,
                session_id,
                "Цикл прерван: Polygram был закрыт до результата. Автоматического повтора не было."
                    .to_owned(),
                format!("{session_id}:interrupted"),
                Vec::new(),
                SessionStatus::Error,
            );
        }
        !interrupted.is_empty()
    }
}

fn last_number(sessions: &[ChatSession]) -> u32 {
    sessions
        .iter()
        .map(|session| session.number)
        .max()
        .unwrap_or_default()
}

fn has_unassigned(messages: &[SidebarMessage]) -> bool {
    messages.iter().any(|message| message.session_id.is_none())
}

impl SidebarSnapshot {
    /// В снимке есть переписка, ещё не разложенная по сессиям.
    pub fn needs_session_migration(&self) -> bool {
        self.chats.values().any(|messages| has_unassigned(messages))
    }
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;

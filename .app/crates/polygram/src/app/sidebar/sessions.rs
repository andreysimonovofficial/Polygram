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
    state::{ChatWidget, MessageRole, SidebarMessage, SidebarSnapshot, SidebarState},
};
use crate::app::{
    claude::{Approval, ClaudeStep},
    id::unique_id,
    usage::{SessionUsage, Usage},
};

mod model;
pub use model::*;
mod answers;
mod lifecycle;
mod migration;
use migration::*;

const TITLE_LIMIT: usize = 60;
/// Сколько прошлых работ видит агент и сколько знаков ответа каждой.
const LAST_WORKS: usize = 7;
const WORK_ANSWER: usize = 200;
const TIME_FORMAT: &str = "%d.%m.%Y %H:%M";
pub const LEGACY_TITLE: &str = "История до сессий";
/// Название сессии Поли до первого сообщения пользователя.
pub const NEW_TITLE: &str = "Новая сессия";

/// Так начинается `event_id` возвращённого ответа.
pub const ANSWER: &str = "answer:";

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
        sessions
            .iter()
            .rfind(|session| !session.is_apart())
            .or(sessions.last())
    }

    /// Сессия участника Совещания: прежняя продолжается, при первом слове начинается новая.
    pub fn meeting_session(&mut self, target_id: &str, known: &str, topic: &str) -> String {
        if let Some(session) = self.session_mut(target_id, known) {
            session.status = SessionStatus::Running;
            session.finished = None;
            session.archived = false;
            return known.to_owned();
        }
        let initiator = SessionInitiator::Meeting {
            name: topic.to_owned(),
        };
        self.push_session(
            target_id,
            initiator,
            format!("Совещание: {topic}"),
            SessionStatus::Running,
        )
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

    fn session_mut(&mut self, target_id: &str, session_id: &str) -> Option<&mut ChatSession> {
        self.sessions
            .get_mut(target_id)?
            .iter_mut()
            .find(|session| session.id == session_id)
    }

    /// Последняя работа, которую Процесс начал сам или по кнопке.
    pub fn last_start(&self, target_id: &str) -> Option<&ChatSession> {
        self.chat_sessions(target_id)
            .iter()
            .rev()
            .find(|session| session.initiator == SessionInitiator::Production)
    }

    /// Состояние начатой Процессом работы, пока она не закончена.
    pub fn running_start(&self, target_id: &str) -> Option<SessionStatus> {
        self.chat_sessions(target_id)
            .iter()
            .find(|session| {
                session.initiator == SessionInitiator::Production && session.status.is_open()
            })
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
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;

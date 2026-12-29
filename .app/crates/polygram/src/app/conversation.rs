//! Что агент помнит из переписки. Она хранится в карте, поэтому Polygram сам передаёт
//! агенту слова, которых тот не слышал, и образец прошлой работы.
//!
//! Решение описано в `docs/DECISIONS/ADR-007-chat-sessions.md`.

use super::claude::ASKED;
use super::node_agents::message_attachment_lines;
use super::sidebar::sessions::SessionInitiator;
use super::sidebar::state::{MessageRole, SidebarMessage, WorkSample};
use super::PolygramApp;

/// Сколько знаков разговора получает агент, который его не слышал.
pub(crate) const WORDS_LIMIT: usize = 30_000;
/// Образец короче: он показывает готовую работу, а не пересказывает её историю.
const SAMPLE_LIMIT: usize = 8_000;
/// Звонок продолжает разговор из чата и помнит его почти целиком, но начинается сразу.
const CALL_LIMIT: usize = 20_000;

/// Кто отметил результат. Отметку человека не заменяет отметка агента,
/// а отметку руководителя — отметка самого исполнителя.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Marker {
    Worker = 0,
    Supervisor = 1,
    Person = 2,
}

/// Текст сообщения вместе с отправителем и вложениями.
pub(crate) fn message_text(message: &SidebarMessage) -> String {
    let mut text = String::new();
    if let Some(source_name) = message.source_name.as_deref() {
        text.push_str(&format!(
            "Сообщение от узла «{source_name}» (#{}).\n",
            message.source_id.as_deref().unwrap_or("неизвестно")
        ));
    }
    text.push_str(&message.text);
    let attachments = message_attachment_lines(&message.widgets);
    if !attachments.is_empty() {
        text.push_str("\nВложения и доказательства:\n");
        for attachment in attachments {
            text.push_str(&format!("- {attachment}\n"));
        }
    }
    text
}

/// Последние сообщения в пределах `limit` знаков; у самого раннего остаётся конец.
pub(crate) fn last_words<'a>(
    messages: impl DoubleEndedIterator<Item = &'a SidebarMessage>,
    limit: usize,
) -> Vec<(MessageRole, String)> {
    let mut words = Vec::new();
    let mut left = limit;
    for message in messages.rev() {
        let text = message_text(message);
        let length = text.chars().count();
        if length > left {
            if left > 0 {
                let end: String = text.chars().skip(length - left).collect();
                words.push((message.role, format!("…{end}")));
            }
            break;
        }
        left -= length;
        words.push((message.role, text));
    }
    words.reverse();
    words
}

fn transcript<'a>(messages: impl DoubleEndedIterator<Item = &'a SidebarMessage>, limit: usize) -> String {
    let line = |(role, text): (MessageRole, String)| {
        let author = if role == MessageRole::User { "Собеседник" } else { "Ты" };
        format!("{author}: {text}")
    };
    last_words(messages, limit).into_iter().map(line).collect::<Vec<_>>().join("\n")
}

impl PolygramApp {
    fn session_messages<'a>(&'a self, target_id: &str, session_id: &'a str) -> impl DoubleEndedIterator<Item = &'a SidebarMessage> {
        let messages = self.sidebar.chats.get(target_id).map_or(&[][..], Vec::as_slice);
        messages.iter().filter(move |message| message.session_id.as_deref() == Some(session_id))
    }

    /// Слова сессии до сообщения `event_id`, которых агент не слышал. `heard` узнаёт
    /// ответ самого агента: всё до него он помнит.
    pub(crate) fn missed_words(
        &self,
        target_id: &str,
        session_id: &str,
        event_id: &str,
        heard: impl Fn(&SidebarMessage) -> bool,
    ) -> Option<String> {
        let messages: Vec<_> = self.session_messages(target_id, session_id).collect();
        let current = messages
            .iter()
            .rposition(|message| message.event_id.as_deref() == Some(event_id))
            .or_else(|| messages.iter().rposition(|message| message.role == MessageRole::User))?;
        let from = messages.iter().rposition(|message| heard(message)).map_or(0, |index| index + 1);
        let asked = |message: &SidebarMessage| message.event_id.as_deref().is_some_and(|id| id.starts_with(ASKED));
        let missed: Vec<_> = messages.get(from..current)?.iter().copied().filter(|message| !asked(message)).collect();
        let words = transcript(missed.into_iter(), WORDS_LIMIT);
        (!words.is_empty()).then(|| format!("Раньше в этом разговоре:\n{words}"))
    }

    /// Последние слова чата: звонок продолжает тот же разговор.
    pub(crate) fn call_words(&self, target_id: &str) -> String {
        let session = self.sidebar.conversation_session(target_id).unwrap_or_default();
        transcript(self.session_messages(target_id, &session), CALL_LIMIT)
    }

    /// Последняя принятая работа вместе с поправками. Её получает только новая работа:
    /// разговор, который человек начал кнопкой, начинается с чистого листа.
    pub(crate) fn work_sample(&self, target_id: &str, session_id: &str) -> Option<String> {
        let session = self.sidebar.session(target_id, session_id)?;
        if matches!(session.initiator, SessionInitiator::User | SessionInitiator::Voice | SessionInitiator::Meeting { .. }) {
            return None;
        }
        let sample = self.sidebar.node_config(target_id).sample?;
        let source = self.sidebar.session_of_event(target_id, &sample.event_id)?;
        if source == session_id {
            return None;
        }
        let messages: Vec<_> = self.session_messages(target_id, &source).collect();
        let marked = messages
            .iter()
            .rposition(|message| message.event_id.as_deref() == Some(&sample.event_id))?;
        let words = transcript(messages[..=marked].iter().copied(), SAMPLE_LIMIT);
        Some(format!(
            "Образец: последняя принятая работа вместе с поправками. Учти поправки и делай так же, \
             если новая задача не просит другого.\n{words}"
        ))
    }

    /// Отмеченный ответ становится образцом следующих работ.
    pub(crate) fn remember_sample(&mut self, target_id: &str, event_id: Option<String>, marker: Marker) {
        let Some(event_id) = event_id else { return };
        let mut config = self.sidebar.node_config(target_id);
        let rank = marker as u8;
        let kept = config
            .sample
            .as_ref()
            .is_some_and(|sample| sample.rank > rank && self.sidebar.session_of_event(target_id, &sample.event_id).is_some());
        if !kept {
            config.sample = Some(WorkSample { event_id, rank });
            self.sidebar.set_node_config(target_id, config);
        }
    }
}

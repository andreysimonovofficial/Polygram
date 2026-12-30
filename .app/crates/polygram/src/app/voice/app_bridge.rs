use crate::app::conversation::{last_words, message_text, WORDS_LIMIT};
use crate::app::id::unique_id;
use crate::app::persistence;
use crate::app::sidebar::model::{SidebarTarget, SidebarTargetKind, AGENT_ROOT_ID};
use crate::app::sidebar::sessions::SessionStatus;
use crate::app::sidebar::state::{ChatWidget, MessageRole, NodeEntityKind, SidebarMessage};
use crate::app::PolygramApp;

use super::config::VoiceMode;
use super::protocol::CallSpec;
use super::text_request::{TextRequestSpec, MEMORY};
use super::TextHistoryMessage;

mod messages;
use messages::*;
mod calls;

/// Из стольких последних сообщений человека Поли получает приложенные файлы.
const LAST_ASKED: usize = 6;
const FILES_AT_ONCE: usize = 10;

impl PolygramApp {
    /// Принимает финальные сообщения и удаляет JSON только после durable-сохранения.
    pub(crate) fn tick_voice(&mut self) {
        if self.voice.quick.pressed() {
            self.quick_call();
        }
        self.end_call_with_deleted_node();
        let mut events = self.voice.tick();
        events.retain(|event| {
            let memory = event.target_id == MEMORY;
            if memory {
                if !self.learn_tool_names(&event.event_id, &event.response)
                    && !self.service_answered(&event.event_id, &event.response)
                {
                    self.remember(&event.event_id, &event.response);
                }
                self.voice.ack_event(&event.event_id);
            }
            !memory
        });
        if events.iter().any(|event| event.target_id == AGENT_ROOT_ID) {
            self.poly_talked();
        }
        if !events.is_empty() {
            let mut changed = false;
            let mut answered = Vec::new();
            for event in &events {
                let others = std::mem::take(&mut changed);
                if event.target_id == AGENT_ROOT_ID {
                    changed |= self.sidebar.append_voice_turn_with_widgets(
                        &event.event_id,
                        &event.last_heard,
                        &event.response,
                        &event.error,
                        Vec::new(),
                    );
                } else if event.call {
                    changed |= self.sidebar.append_call_turn(
                        &event.target_id,
                        &event.event_id,
                        &event.last_heard,
                        &event.response,
                    );
                } else {
                    let (text, status) = if event.error.is_empty() {
                        (event.response.clone(), SessionStatus::Done)
                    } else {
                        (event.error.clone(), SessionStatus::Error)
                    };
                    let session_id = self
                        .sidebar
                        .session_by_cycle(&event.target_id, &event.event_id);
                    if let Some(session_id) = &session_id {
                        self.sidebar
                            .close_cycle(&event.target_id, session_id, &event.event_id);
                        answered.push((event.target_id.clone(), session_id.clone()));
                    }
                    changed |= match session_id {
                        Some(session_id) => self.sidebar.complete_session(
                            &event.target_id,
                            &session_id,
                            text,
                            event.event_id.clone(),
                            Vec::new(),
                            status,
                        ),
                        None => self.sidebar.append_message_once(
                            &event.target_id,
                            MessageRole::Agent,
                            text,
                            event.event_id.clone(),
                        ),
                    };
                }
                // Уже записанный ответ второй раз в счёт не идёт.
                if changed {
                    self.count_answer(event);
                }
                changed |= others;
            }
            if changed {
                match persistence::save_now_result(self) {
                    Ok(()) => {
                        for event in &events {
                            self.voice.ack_event(&event.event_id);
                        }
                    }
                    Err(error) => eprintln!("Не удалось сохранить сообщения Поли: {error}"),
                }
            } else {
                for event in &events {
                    self.voice.ack_event(&event.event_id);
                }
            }
            for (worker, session_id) in answered {
                self.return_answer(&worker, &session_id);
            }
        }

        // Только теперь ответ предыдущего запроса виден следующему в истории.
        self.refresh_queued_text_requests();
        self.voice.pump_text_requests();
        self.tick_memory();
    }

    /// Цену Gemini не называет, поэтому в счёт идут только токены.
    fn count_answer(&mut self, event: &super::protocol::VoiceMessageEvent) {
        let ids = [
            event.event_id.clone(),
            format!("{}:agent", event.event_id),
            format!("{}:user", event.event_id),
        ];
        if let Some(session) = ids
            .iter()
            .find_map(|id| self.sidebar.session_of_event(&event.target_id, id))
        {
            self.sidebar.add_usage(
                &event.target_id,
                &session,
                event.usage,
                false,
                event.call,
                1,
            );
        }
    }
}

use crate::app::id::unique_id;
use crate::app::persistence;
use crate::app::sidebar::model::{SidebarTarget, AGENT_ROOT_ID};
use crate::app::sidebar::state::MessageRole;
use crate::app::PolygramApp;

use super::config::VoiceMode;
use super::TextHistoryMessage;

impl PolygramApp {
    /// Принимает финальные сообщения и удаляет JSON только после durable-сохранения.
    pub(crate) fn tick_voice(&mut self) {
        let events = self.voice.tick();
        if events.is_empty() {
            return;
        }
        let mut changed = false;
        for event in &events {
            if event.target_id == AGENT_ROOT_ID {
                changed |= self.sidebar.append_voice_turn(
                    &event.event_id,
                    &event.last_heard,
                    &event.response,
                    &event.error,
                );
            } else {
                let text = if event.error.is_empty() {
                    event.response.clone()
                } else {
                    event.error.clone()
                };
                changed |= self.sidebar.append_message_once(
                    &event.target_id,
                    MessageRole::Agent,
                    text,
                    event.event_id.clone(),
                );
            }
        }
        if !changed {
            for event in &events {
                self.voice.ack_event(&event.event_id);
            }
            return;
        }
        match persistence::save_now_result(self) {
            Ok(()) => {
                for event in &events {
                    self.voice.ack_event(&event.event_id);
                }
            }
            Err(error) => eprintln!("Не удалось сохранить сообщения Поли: {error}"),
        }
    }

    pub(crate) fn submit_poly_text(&mut self) {
        self.submit_sidebar_text(&SidebarTarget::poly());
    }

    /// Добавляет текст пользователя и запускает реальное TEXT-поручение выбранной цели.
    pub(crate) fn submit_sidebar_text(&mut self, target: &SidebarTarget) {
        let text = self.sidebar.composer.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let target_id = target.id.as_str();
        let history: Vec<TextHistoryMessage> = self
            .sidebar
            .chats
            .get(target_id)
            .into_iter()
            .flatten()
            .rev()
            .take(20)
            .map(|message| TextHistoryMessage {
                role: match message.role {
                    MessageRole::User => "user".to_owned(),
                    MessageRole::Agent => "model".to_owned(),
                },
                text: message.text.clone(),
            })
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let request_id = unique_id("poly_text");
        self.sidebar.append_message_once(
            target_id,
            MessageRole::User,
            text.clone(),
            format!("{request_id}:user"),
        );
        self.sidebar.composer.clear();
        if let Err(error) =
            self.voice
                .start_text_request(request_id.clone(), target_id.to_owned(), &text, &history)
        {
            self.sidebar.append_message_once(
                target_id,
                MessageRole::Agent,
                format!("Не удалось выполнить поручение: {error}"),
                format!("{request_id}:agent"),
            );
        }
        persistence::save_now(self);
    }

    /// Кнопка «Разговор»: всегда запускает Gemini Live или останавливает текущий разговор.
    pub(crate) fn toggle_gemini_live(&mut self) {
        if self.voice.active() {
            self.voice.stop();
        } else {
            self.voice.set_mode(VoiceMode::GeminiLive);
            self.voice.start();
        }
    }

    /// Останавливает микрофон и текстовый процесс при закрытии приложения.
    pub(crate) fn stop_voice(&mut self) {
        self.voice.shutdown();
    }
}

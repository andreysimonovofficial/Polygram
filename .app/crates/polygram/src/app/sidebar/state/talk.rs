//! Реплики: запись в чат, ответы и доказательства.

use super::*;

impl SidebarState {
    /// Добавляет финальное сообщение один раз по стабильному ID события.
    pub fn append_message_once(
        &mut self,
        target_id: &str,
        role: MessageRole,
        text: String,
        event_id: String,
    ) -> bool {
        self.append_widget_message_once(target_id, role, text, event_id, Vec::new())
    }

    /// Добавляет сохраняемое сообщение с универсальными виджетами ровно один раз.
    /// Сообщение пользователя открывает новую сессию сотрудника или продолжает сессию Поли,
    /// сообщение агента — уведомление.
    pub fn append_widget_message_once(
        &mut self,
        target_id: &str,
        role: MessageRole,
        text: String,
        event_id: String,
        widgets: Vec<ChatWidget>,
    ) -> bool {
        if self.is_empty_or_known(target_id, &text, &event_id, &widgets) {
            return false;
        }
        let session_id = match role {
            MessageRole::User => {
                self.begin_session(target_id, SessionInitiator::User, &text, &widgets)
            }
            MessageRole::Agent => self.notice_session(target_id, &text),
        };
        let mut message = SidebarMessage::new(role, text, &session_id);
        message.event_id = Some(event_id);
        message.widgets = widgets;
        self.push_message(target_id, message);
        true
    }

    /// Пустое сообщение или уже записанное событие не добавляется.
    pub(in super::super) fn is_empty_or_known(
        &self,
        target_id: &str,
        text: &str,
        event_id: &str,
        widgets: &[ChatWidget],
    ) -> bool {
        (text.trim().is_empty() && widgets.is_empty())
            || self.chats.get(target_id).is_some_and(|messages| {
                messages
                    .iter()
                    .any(|message| message.event_id.as_deref() == Some(event_id))
            })
    }

    pub(in super::super) fn push_message(&mut self, target_id: &str, message: SidebarMessage) {
        self.chats
            .entry(target_id.to_owned())
            .or_default()
            .push(message);
    }

    /// Добавляет входящее сообщение другого узла вместе с разрешёнными вложениями.
    pub fn append_routed_message_once(
        &mut self,
        target_id: &str,
        source_id: &str,
        source_name: &str,
        text: String,
        event_id: String,
        widgets: Vec<ChatWidget>,
        hop: u8,
    ) -> bool {
        if self.is_empty_or_known(target_id, &text, &event_id, &widgets) {
            return false;
        }
        let initiator = SessionInitiator::Node {
            name: source_name.to_owned(),
        };
        let session_id = self.begin_session(target_id, initiator, &text, &widgets);
        let mut message = SidebarMessage::new(MessageRole::User, text, &session_id);
        message.event_id = Some(event_id);
        message.widgets = widgets;
        message.source_id = Some(source_id.to_owned());
        message.source_name = Some(source_name.to_owned());
        message.hop = hop;
        self.push_message(target_id, message);
        true
    }

    /// Процесс начинает работу: задание составил сам Polygram, поэтому отправителя-узла нет.
    pub fn append_start(
        &mut self,
        target_id: &str,
        text: String,
        event_id: String,
        widgets: Vec<ChatWidget>,
        source: Option<SessionLink>,
    ) {
        let session_id = self.begin_session(
            target_id,
            SessionInitiator::Production,
            "Старт по Запросу",
            &[],
        );
        if let Some(source) = source {
            self.link_session(target_id, &session_id, source);
        }
        let mut message = SidebarMessage::new(MessageRole::User, text, &session_id);
        message.event_id = Some(event_id);
        message.widgets = widgets;
        message.source_id = Some(REQUEST_SOURCE.to_owned());
        self.push_message(target_id, message);
    }

    /// Превращает финальный голосовой turn в обычные сообщения user/agent.
    pub fn append_voice_turn(
        &mut self,
        event_id: &str,
        heard: &str,
        response: &str,
        error: &str,
    ) -> bool {
        self.append_voice_turn_with_widgets(event_id, heard, response, error, Vec::new())
    }

    pub fn append_voice_turn_with_widgets(
        &mut self,
        event_id: &str,
        heard: &str,
        response: &str,
        error: &str,
        agent_widgets: Vec<ChatWidget>,
    ) -> bool {
        let user_event = format!("{event_id}:user");
        let mut changed = false;
        if !self.is_empty_or_known(AGENT_ROOT_ID, heard, &user_event, &[]) {
            let session_id = self.begin_session(AGENT_ROOT_ID, SessionInitiator::Voice, heard, &[]);
            let mut message = SidebarMessage::new(MessageRole::User, heard.to_owned(), &session_id);
            message.event_id = Some(user_event.clone());
            self.push_message(AGENT_ROOT_ID, message);
            changed = true;
        }
        let (agent_text, status) = if error.trim().is_empty() {
            (response.to_owned(), SessionStatus::Done)
        } else {
            (
                format!("Не удалось выполнить поручение: {error}"),
                SessionStatus::Error,
            )
        };
        // Текстовый запрос узнаётся по request_id, голосовая реплика — по своему событию.
        let session_id = self
            .session_by_cycle(AGENT_ROOT_ID, event_id)
            .or_else(|| self.session_of_event(AGENT_ROOT_ID, &user_event));
        let agent_event = format!("{event_id}:agent");
        let Some(session_id) = session_id else {
            return changed
                | self.append_widget_message_once(
                    AGENT_ROOT_ID,
                    MessageRole::Agent,
                    agent_text,
                    agent_event,
                    agent_widgets,
                );
        };
        self.close_cycle(AGENT_ROOT_ID, &session_id, event_id);
        changed
            | self.complete_session(
                AGENT_ROOT_ID,
                &session_id,
                agent_text,
                agent_event,
                agent_widgets,
                status,
            )
    }

    /// Реплика звонка Отделу или Процессу: весь звонок — одна сессия чата.
    pub fn append_call_turn(
        &mut self,
        target_id: &str,
        event_id: &str,
        heard: &str,
        response: &str,
    ) -> bool {
        if heard.trim().is_empty() && response.trim().is_empty() {
            return false;
        }
        let user_event = format!("{event_id}:user");
        let agent_event = format!("{event_id}:agent");
        if [&user_event, &agent_event]
            .iter()
            .any(|event| self.session_of_event(target_id, event).is_some())
        {
            return false;
        }
        // ID реплики — «звонок:номер», поэтому прежние реплики узнаются по началу.
        let call = event_id.rsplit_once(':').map_or(event_id, |(call, _)| call);
        let prefix = format!("{call}:");
        let known = self.chats.get(target_id).and_then(|messages| {
            messages
                .iter()
                .rev()
                .find(|message| {
                    message
                        .event_id
                        .as_deref()
                        .is_some_and(|id| id.starts_with(&prefix))
                })
                .and_then(|message| message.session_id.clone())
        });
        let session_id = match known {
            Some(id) => {
                if !heard.trim().is_empty() {
                    self.name_new_session(target_id, &id, heard);
                }
                id
            }
            None => {
                let title = if heard.trim().is_empty() {
                    NEW_TITLE
                } else {
                    heard
                };
                self.begin_session(target_id, SessionInitiator::Voice, title, &[])
            }
        };
        if !heard.trim().is_empty() {
            let mut message = SidebarMessage::new(MessageRole::User, heard.to_owned(), &session_id);
            message.event_id = Some(user_event);
            self.push_message(target_id, message);
        }
        self.complete_session(
            target_id,
            &session_id,
            response.to_owned(),
            agent_event,
            Vec::new(),
            SessionStatus::Done,
        );
        true
    }

    /// Добавить сообщение и краткую локальную активность агента на 250 мс.
    pub fn send_message(&mut self, target_id: &str, target_name: &str) -> bool {
        let text = self.composer.trim().to_owned();
        if text.is_empty() {
            return false;
        }
        let session_id = self.begin_session(target_id, SessionInitiator::User, &text, &[]);
        self.push_message(
            target_id,
            SidebarMessage::new(MessageRole::User, text, &session_id),
        );
        self.composer.clear();
        self.evidence.remove(target_id);
        self.pending_replies.push_back(PendingReply {
            target_id: target_id.to_owned(),
            target_name: target_name.to_owned(),
            session_id,
            due: Instant::now() + Duration::from_millis(250),
        });
        true
    }

    /// Применить ответы, время которых наступило. Возвращает `true` при изменении чата.
    pub fn tick_pending_replies(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        while self
            .pending_replies
            .front()
            .is_some_and(|pending| pending.due <= now)
        {
            let Some(pending) = self.pending_replies.pop_front() else {
                break;
            };
            self.complete_session(
                &pending.target_id,
                &pending.session_id,
                format!("Запрос для «{}» сохранён в чате.", pending.target_name),
                format!("{}:reply", pending.session_id),
                Vec::new(),
                SessionStatus::Done,
            );
            changed = true;
        }
        changed
    }

    pub fn has_pending_replies(&self) -> bool {
        !self.pending_replies.is_empty()
    }

    #[allow(dead_code)] // Точка подключения реальных событий выполнения агента.
    pub fn set_evidence(&mut self, target_id: &str, evidence: Vec<Evidence>) {
        self.evidence.insert(target_id.to_owned(), evidence);
    }

    pub fn current_evidence(&self, target_id: &str) -> Option<&Evidence> {
        self.evidence.get(target_id).and_then(|items| items.last())
    }
}

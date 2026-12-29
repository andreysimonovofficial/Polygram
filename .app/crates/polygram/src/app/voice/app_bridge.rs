use crate::app::conversation::{last_words, message_text, WORDS_LIMIT};
use crate::app::id::unique_id;
use crate::app::persistence;
use crate::app::sidebar::model::{SidebarTarget, SidebarTargetKind, AGENT_ROOT_ID};
use crate::app::sidebar::sessions::SessionStatus;
use crate::app::sidebar::state::{ChatAction, ChatActionKind, ChatWidget, MessageRole, NodeEntityKind, SidebarMessage};
use crate::app::PolygramApp;
use serde_json::json;

use super::config::VoiceMode;
use super::protocol::CallSpec;
use super::text_request::TextRequestSpec;
use super::TextHistoryMessage;

/// Из стольких последних сообщений человека Поли получает приложенные файлы.
const LAST_ASKED: usize = 6;
const FILES_AT_ONCE: usize = 10;

pub(super) fn fixed_task_params_from_response(response: &str) -> Option<serde_json::Value> {
    if !response.to_lowercase().contains("зафиксировала") {
        return None;
    }

    let title_start = response.find('«')?;
    let title = response[title_start + '«'.len_utf8()..]
        .split('»')
        .next()?
        .trim()
        .to_owned();
    if title.is_empty() {
        return None;
    }

    let after_marker = |text: &str, marker: &str| {
        let start = text.find(marker)?;
        let value = text[start + marker.len()..].split(['.', ',', '»']).next()?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_owned())
    };

    let goal = after_marker(response, "Цель —")?;
    let result = after_marker(response, "результат —")?;
    let folded = response.to_lowercase();
    let constraints = if folded.contains("ограничения отсутствуют")
        || folded.contains("ограничений нет")
        || folded.contains("ограничения нет")
    {
        "не указаны".to_owned()
    } else {
        after_marker(response, "ограничения —").unwrap_or_else(|| "не указаны".to_owned())
    };

    Some(json!({
        "title": title,
        "text": response,
        "append": false,
        "goal": goal,
        "result": result,
        "constraints": constraints,
    }))
}

impl PolygramApp {
    /// Принимает финальные сообщения и удаляет JSON только после durable-сохранения.
    pub(crate) fn tick_voice(&mut self) {
        if self.voice.quick.pressed() {
            self.quick_call();
        }
        self.end_call_with_deleted_node();
        let events = self.voice.tick();
        if !events.is_empty() {
            let mut changed = false;
            let mut answered = Vec::new();
            for event in &events {
                let others = std::mem::take(&mut changed);
                if event.target_id == AGENT_ROOT_ID {
                    let mut recorded = self.voice.consume_notes_change();
                    if event.error.is_empty() && !recorded {
                        // Поли сказала «Зафиксировала», но инструмент не вызвала.
                        if let Some(params) = fixed_task_params_from_response(&event.response) {
                            match crate::app::mcp::commands::fix_task(self, &params) {
                                Ok(_) => recorded = self.voice.consume_notes_change(),
                                Err(error) => {
                                    eprintln!("Не удалось повторно зафиксировать задачу: {error}")
                                }
                            }
                        }
                    }
                    let widgets = if event.error.is_empty()
                        && event.response.to_lowercase().contains("зафиксиров")
                        && recorded
                    {
                        vec![ChatWidget::Actions {
                            actions: vec![ChatAction {
                                id: "open-todo".to_owned(),
                                label: "To-Do".to_owned(),
                                kind: ChatActionKind::OpenTodo {
                                    target_id: self.sidebar.last_todo_owner.clone(),
                                },
                            }],
                        }]
                    } else {
                        Vec::new()
                    };
                    changed |= self.sidebar.append_voice_turn_with_widgets(
                        &event.event_id,
                        &event.last_heard,
                        &event.response,
                        &event.error,
                        widgets,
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
    }

    /// Цену Gemini не называет, поэтому в счёт идут только токены.
    fn count_answer(&mut self, event: &super::protocol::VoiceMessageEvent) {
        let ids = [event.event_id.clone(), format!("{}:agent", event.event_id), format!("{}:user", event.event_id)];
        if let Some(session) = ids.iter().find_map(|id| self.sidebar.session_of_event(&event.target_id, id)) {
            self.sidebar.add_usage(&event.target_id, &session, event.usage, false, event.call, 1);
        }
    }

    /// Обновляет отложенные запросы после записи новых ответов, сохраняя их исходный trigger.
    pub(super) fn refresh_queued_text_requests(&mut self) {
        let objects = self.engine.geometry().objects;
        let updates = self
            .voice
            .pending_text_requests
            .iter()
            .filter_map(|spec| {
                let trigger_event_id = spec.trigger_event_id.as_deref()?;
                let (text, history) =
                    self.refreshed_conversation(&spec.target_id, trigger_event_id)?;
                let target = if spec.target_id == AGENT_ROOT_ID {
                    SidebarTarget::poly()
                } else {
                    SidebarTarget::resolve(&objects, Some(&spec.target_id))
                };
                if target.id != spec.target_id {
                    return None;
                }
                let session_id = self.sidebar.session_of_event(&target.id, trigger_event_id);
                Some((
                    spec.request_id.clone(),
                    text,
                    history,
                    self.node_rules(&target),
                    self.node_news(&target, session_id.as_deref()),
                ))
            })
            .collect::<Vec<_>>();

        for spec in &mut self.voice.pending_text_requests {
            if let Some((_, text, history, system_instruction, node_state)) = updates
                .iter()
                .find(|(request_id, ..)| request_id == &spec.request_id)
            {
                spec.text.clone_from(text);
                spec.history.clone_from(history);
                spec.system_instruction.clone_from(system_instruction);
                spec.node_state.clone_from(node_state);
                spec.poly_description = if spec.target_id == AGENT_ROOT_ID {
                    self.sidebar.poly_description.clone()
                } else {
                    String::new()
                };
            }
        }
    }

    fn refreshed_conversation(
        &self,
        target_id: &str,
        trigger_event_id: &str,
    ) -> Option<(String, Vec<TextHistoryMessage>)> {
        let messages = self.sidebar.chats.get(target_id)?;
        let trigger_index = messages.iter().position(|message| {
            message.event_id.as_deref() == Some(trigger_event_id)
                && message.role == MessageRole::User
        })?;
        let text = message_text(&messages[trigger_index]);
        // Ответ, пришедший, пока сообщение ждало очереди, агент тоже помнит.
        let previous = messages
            .iter()
            .enumerate()
            .filter(|(index, message)| {
                *index < trigger_index
                    || (*index > trigger_index && message.role == MessageRole::Agent)
            })
            .map(|(_, message)| message)
            .collect();
        let session_id = messages[trigger_index].session_id.as_deref();
        let history = history_messages(self.conversation(target_id, session_id, previous));
        Some((text, history))
    }

    pub(crate) fn submit_poly_text(&mut self) {
        self.submit_sidebar_text(&SidebarTarget::poly());
    }

    /// Добавляет текст пользователя и запускает реальное TEXT-поручение выбранной цели.
    pub(crate) fn submit_sidebar_text(&mut self, target: &SidebarTarget) {
        let text = self.sidebar.composer.trim().to_owned();
        if text.is_empty() && self.sidebar.pending_attachments.is_empty() {
            return;
        }
        let target_id = target.id.clone();
        self.sidebar.composer.clear();
        if target.kind == SidebarTargetKind::Poly && self.sidebar.outgoing_target.is_none() {
            let plain = self.sidebar.pending_attachments.is_empty();
            if self.hide_key(&text) || plain && self.answer_here(&text) {
                persistence::save_now(self);
                return;
            }
        }

        // В режиме супервайзера тот же composer отправляет сообщение от Отдела ребёнку.
        if let Some(child_id) = self.sidebar.outgoing_target.take() {
            let attachments = self.sidebar.pending_attachments.clone();
            match self.route_node_message(&target_id, None, &child_id, text, attachments, 0, None) {
                Ok(_) => self.sidebar.pending_attachments.clear(),
                Err(error) => {
                    self.sidebar.append_message_once(
                        &target_id,
                        MessageRole::Agent,
                        format!("Не удалось передать сообщение: {error}"),
                        unique_id("node-route-error"),
                    );
                    persistence::save_now(self);
                }
            }
            return;
        }

        let request_id = unique_id("poly_text");
        let attachments = std::mem::take(&mut self.sidebar.pending_attachments);
        self.sidebar.append_widget_message_once(
            &target_id,
            MessageRole::User,
            text,
            format!("{request_id}:user"),
            attachments,
        );

        // Человек получает сообщение, но никогда не запускает автоматический ответ модели.
        if target.kind != SidebarTargetKind::Poly
            && self.sidebar.node_entity(&target_id).is_person()
        {
            persistence::save_now(self);
            return;
        }
        let _ = self.queue_node_agent_reply(&target_id, 0);
        persistence::save_now(self);
    }

    /// Ручной ответ от имени узла-человека снимает состояние ожидания без вызова LLM.
    pub(crate) fn submit_human_reply(&mut self, target: &SidebarTarget) {
        let text = self.sidebar.composer.trim().to_owned();
        if (text.is_empty() && self.sidebar.pending_attachments.is_empty())
            || target.kind == SidebarTargetKind::Poly
            || !self.sidebar.node_entity(&target.id).is_person()
        {
            return;
        }
        let attachments = std::mem::take(&mut self.sidebar.pending_attachments);
        let event_id = unique_id("human-reply");
        let awaiting = self.sidebar.awaiting_session(&target.id);
        match awaiting.clone() {
            Some(session_id) => self.sidebar.complete_session(
                &target.id,
                &session_id,
                text,
                event_id,
                attachments,
                SessionStatus::Done,
            ),
            None => self.sidebar.append_widget_message_once(
                &target.id,
                MessageRole::Agent,
                text,
                event_id,
                attachments,
            ),
        };
        self.sidebar.composer.clear();
        if let Some(session_id) = awaiting {
            self.return_answer(&target.id, &session_id);
        }
        persistence::save_now(self);
    }

    /// Ставит ответ конкретного узла в очередь после уже сохранённого последнего входящего.
    pub(crate) fn queue_node_agent_reply(
        &mut self,
        target_id: &str,
        hop: u8,
    ) -> Result<bool, String> {
        let objects = self.engine.geometry().objects;
        let target = if target_id == AGENT_ROOT_ID {
            SidebarTarget::poly()
        } else {
            SidebarTarget::resolve(&objects, Some(target_id))
        };
        if target.id != target_id {
            return Ok(false);
        }
        if self.sidebar.node_entity(target_id) == NodeEntityKind::Department && target_id != AGENT_ROOT_ID {
            return self.hand_to_department(target_id, hop);
        }
        let Some(incoming) = self
            .sidebar
            .chats
            .get(target_id)
            .and_then(|messages| messages.last())
            .cloned()
        else {
            return Ok(false);
        };
        if incoming.role != MessageRole::User {
            return Ok(false);
        }
        let history = self.node_text_history(target_id, true);
        let files = self.files_of_talk(target_id);
        let mut text = message_text(&incoming);
        let request_id = unique_id("poly_text");
        let session_id = incoming.session_id.clone().unwrap_or_default();
        if target_id == AGENT_ROOT_ID {
            text += &self.note_orders_context(&session_id);
        }
        self.sidebar.bind_cycle(target_id, &session_id, &request_id);
        // В звонке отвечает быстрая модель: собеседники не ждут запуска Claude Code.
        if self.sidebar.node_config(target_id).claude.enabled && !self.speaks_in_call(target_id, &session_id) {
            let from_user = incoming.source_id.is_none() || self.person_wrote_to_process(target_id, &session_id);
            let event_id = incoming.event_id.clone().unwrap_or_default();
            let started = self.submit_claude(&target, &request_id, &session_id, &event_id, text, from_user, hop);
            return self.reply_started(target_id, &session_id, &request_id, started);
        }
        let config = if target.kind == SidebarTargetKind::Poly {
            self.voice.text_config()
        } else {
            self.voice
                .node_text_config(target.kind, &self.sidebar.node_config(target_id).model)
                .config
        };
        let system_instruction = self.node_rules(&target);
        let node_state = self.node_news(&target, Some(&session_id));
        let spec = TextRequestSpec {
            request_id: request_id.clone(),
            target_id: target_id.to_owned(),
            text,
            history,
            files,
            config,
            system_instruction,
            node_state,
            poly_description: if target.kind == SidebarTargetKind::Poly {
                self.sidebar.poly_description.clone()
            } else {
                String::new()
            },
            user_name: if target.kind == SidebarTargetKind::Poly {
                self.sidebar.user_name.clone()
            } else {
                String::new()
            },
            trigger_event_id: incoming.event_id.clone(),
            hop,
        };
        let started = self.voice.start_text_request(spec);
        self.reply_started(target_id, &session_id, &request_id, started)
    }

    /// Ошибка запуска сразу видна в чате и закрывает сессию.
    fn reply_started(
        &mut self,
        target_id: &str,
        session_id: &str,
        request_id: &str,
        started: Result<(), String>,
    ) -> Result<bool, String> {
        match started {
            Ok(()) => Ok(true),
            Err(error) => {
                self.sidebar
                    .close_cycle(target_id, session_id, request_id);
                self.sidebar.complete_session(
                    target_id,
                    session_id,
                    format!("Не удалось выполнить поручение: {error}"),
                    format!("{request_id}:agent"),
                    Vec::new(),
                    SessionStatus::Error,
                );
                Err(error)
            }
        }
    }

    /// Агент помнит только свою сессию; ветка — ещё и разговор до выбранного ответа.
    fn conversation<'a>(
        &self,
        target_id: &str,
        session_id: Option<&str>,
        mut messages: Vec<&'a SidebarMessage>,
    ) -> Vec<&'a SidebarMessage> {
        let step = session_id
            .and_then(|id| self.sidebar.session(target_id, id)?.branch.as_deref())
            .and_then(|event_id| {
                messages
                    .iter()
                    .position(|message| message.event_id.as_deref() == Some(event_id))
            })
            .filter(|step| messages[*step].session_id.as_deref() != session_id);
        let earlier = step.map(|step| {
            let earlier: Vec<_> = messages.drain(..=step).collect();
            let source = earlier[step].session_id.as_deref();
            self.conversation(target_id, source, earlier)
        });
        messages.retain(|message| message.session_id.as_deref() == session_id);
        let mut history = earlier.unwrap_or_default();
        history.extend(messages);
        history
    }

    /// Разговор до текущего сообщения; само сообщение передаётся отдельно.
    pub(super) fn node_text_history(&self, target_id: &str, skip_last: bool) -> Vec<TextHistoryMessage> {
        let messages = self
            .sidebar
            .chats
            .get(target_id)
            .map_or(&[][..], Vec::as_slice);
        let session_id = messages
            .last()
            .and_then(|message| message.session_id.as_deref());
        let length = messages.len().saturating_sub(usize::from(skip_last));
        history_messages(self.conversation(target_id, session_id, messages[..length].iter().collect()))
    }

    /// Последние файлы, которые человек сам приложил в этом разговоре: о них спрашивают и дальше.
    /// Файл, названный агентом, сюда не попадает.
    pub(super) fn files_of_talk(&self, target_id: &str) -> Vec<String> {
        let messages = self.sidebar.chats.get(target_id).map_or(&[][..], Vec::as_slice);
        let session = messages.last().and_then(|message| message.session_id.as_ref());
        let asked = messages
            .iter()
            .rev()
            .filter(|message| message.session_id.as_ref() == session && message.role == MessageRole::User && message.source_id.is_none())
            .take(LAST_ASKED);
        let mut files = Vec::new();
        for widget in asked.flat_map(|message| &message.widgets) {
            if let ChatWidget::Image { path, .. } | ChatWidget::File { path, .. } = widget {
                if !files.contains(path) && files.len() < FILES_AT_ONCE {
                    files.push(path.clone());
                }
            }
        }
        files.reverse();
        files
    }

    /// Выбирает локальные файлы для следующего сообщения узла.
    pub(crate) fn pick_sidebar_attachments(&mut self) {
        let Some(paths) = rfd::FileDialog::new().pick_files() else {
            return;
        };
        self.sidebar.pending_attachments.extend(paths.iter().map(|path| crate::app::chat_actions::attachment(path)));
    }

    /// Включает клавишу быстрого звонка.
    pub fn start_quick_call(&mut self, ctx: &egui::Context) {
        self.voice.quick.start(ctx);
    }

    /// Клавиша звонит Поли, а во время любого звонка кладёт трубку.
    fn quick_call(&mut self) {
        if self.meetings.call.is_some() {
            self.end_meeting_call();
        } else if self.voice.active() {
            self.voice.stop();
        } else {
            self.toggle_call(&SidebarTarget::poly());
        }
    }

    /// Кнопка «Звонок»: звонит тому, чей чат открыт, или завершает звонок с ним.
    /// Звонок другому собеседнику сначала завершает текущий.
    pub(crate) fn toggle_call(&mut self, target: &SidebarTarget) {
        if self.voice.active() {
            let same = self.voice.call_target.as_deref() == Some(target.id.as_str());
            self.voice.stop();
            if same {
                return;
            }
        }
        if self.calls_off(&target.id) {
            return;
        }
        self.end_meeting_call();
        self.voice.set_mode(VoiceMode::GeminiLive);
        let call = CallSpec {
            target_id: target.id.clone(),
            poly_description: self.sidebar.poly_description.clone(),
            user_name: self.sidebar.user_name.clone(),
            node_instruction: self.node_system_instruction(target, None),
            words: self.call_words(&target.id),
            voice: self.voice_of(&target.id),
            greeted: !self.voice.greeted.insert(target.id.clone()),
        };
        self.voice.start(&call);
    }

    pub(crate) fn calls_off(&self, target_id: &str) -> bool {
        target_id != AGENT_ROOT_ID && self.sidebar.node_config(target_id).calls_off
    }

    /// Собеседника могли удалить с карты во время звонка.
    fn end_call_with_deleted_node(&mut self) {
        let deleted = self.voice.active()
            && self.voice.call_target.as_deref().is_some_and(|id| {
                id != AGENT_ROOT_ID && !self.canvas.objects.iter().any(|object| object.id == id)
            });
        if deleted {
            self.voice.stop();
        }
    }

    /// Останавливает микрофон, активный текстовый процесс и очередь при закрытии приложения.
    pub(crate) fn stop_voice(&mut self) {
        self.end_meeting_call();
        self.voice.shutdown();
    }
}

fn history_messages(messages: Vec<&SidebarMessage>) -> Vec<TextHistoryMessage> {
    last_words(messages.into_iter(), WORDS_LIMIT)
        .into_iter()
        .map(|(role, text)| TextHistoryMessage {
            role: match role {
                MessageRole::User => "user".to_owned(),
                MessageRole::Agent => "model".to_owned(),
            },
            text,
        })
        .collect()
}

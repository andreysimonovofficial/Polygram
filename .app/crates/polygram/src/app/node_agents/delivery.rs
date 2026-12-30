//! Доставка сообщений между узлами.

use super::*;

impl PolygramApp {
    /// Доставляет сообщение и запускает ответ цели только через единый ingress.
    pub(crate) fn route_node_message(
        &mut self,
        source_id: &str,
        source_session: Option<&str>,
        target_id: &str,
        text: String,
        widgets: Vec<ChatWidget>,
        hop: u8,
        event_id: Option<String>,
    ) -> Result<RoutedMessage, String> {
        let outside = std::mem::take(&mut self.outside_message);
        if source_id == target_id {
            return Err("Узел не может отправить сообщение сам себе.".to_owned());
        }
        if hop > MAX_MESSAGE_HOPS {
            return Err("Достигнут предел автоматической цепочки из четырёх передач.".to_owned());
        }
        let objects = self.engine.geometry().objects;
        let source = if source_id == AGENT_ROOT_ID {
            SidebarTarget::poly()
        } else {
            SidebarTarget::resolve(&objects, Some(source_id))
        };
        let target = if target_id == AGENT_ROOT_ID {
            SidebarTarget::poly()
        } else {
            SidebarTarget::resolve(&objects, Some(target_id))
        };
        if source.id != source_id
            || source.kind == SidebarTargetKind::Poly && source_id != AGENT_ROOT_ID
        {
            return Err(format!("Узел-отправитель не найден: {source_id}"));
        }
        if target.id != target_id
            || target.kind == SidebarTargetKind::Poly && target_id != AGENT_ROOT_ID
        {
            return Err(format!("Узел-получатель не найден: {target_id}"));
        }
        if source_id != AGENT_ROOT_ID
            && !self
                .allowed_message_targets(source_id)
                .iter()
                .any(|allowed| allowed.id == target_id)
        {
            return Err(format!(
                "Маршрут «{}» → «{}» не разрешён иерархией или исходящей связью Результата.",
                source.name, target.name
            ));
        }
        // Агент передаёт задачу внутри своего идущего цикла — на него и ссылаемся.
        let source_session = source_session
            .filter(|id| self.sidebar.session(source_id, id).is_some())
            .map(str::to_owned)
            .or_else(|| self.sidebar.running_request_session(source_id));
        let asked_by = source_session
            .as_deref()
            .and_then(|id| self.sidebar.session(source_id, id))
            .filter(|session| matches!(session.initiator, SessionInitiator::Node { .. }))
            .and_then(|session| session.source.as_ref())
            .is_some_and(|link| link.target_id == target_id);
        if asked_by {
            return Err("Эту задачу дал сам получатель: ответь обычным текстом, Polygram вернёт ответ ему, когда работа закончится.".to_owned());
        }
        // Задача внешнего помощника остаётся такой же, когда Отдел передаёт её дальше.
        let outside = outside
            || source_session
                .as_deref()
                .and_then(|id| self.sidebar.session(source_id, id))
                .is_some_and(|session| session.outside);
        let widgets = transferable_widgets(widgets);
        if text.trim().is_empty() && widgets.is_empty() {
            return Err("Сообщение и передаваемые вложения пусты.".to_owned());
        }
        let event_id =
            event_id.unwrap_or_else(|| unique_id(&format!("node-message-{source_id}-{target_id}")));
        let inserted = self.sidebar.append_routed_message_once(
            target_id,
            source_id,
            &source.name,
            text,
            event_id.clone(),
            widgets,
            hop,
        );
        if !inserted {
            return Err("Сообщение с таким event_id уже существует или пусто.".to_owned());
        }
        let session_id = self
            .sidebar
            .session_of_event(target_id, &event_id)
            .unwrap_or_default();
        if outside {
            self.sidebar.mark_outside(target_id, &session_id);
        }
        if let Some(source_session) = source_session {
            self.sidebar.link_session(
                target_id,
                &session_id,
                SessionLink {
                    target_id: source_id.to_owned(),
                    session_id: source_session,
                },
            );
        }
        let mut reply_queued = false;
        let mut reply_error: Option<String> = None;
        if target.kind != SidebarTargetKind::Poly
            && !self.sidebar.node_entity(target_id).is_person()
        {
            match self.queue_node_agent_reply(target_id, hop) {
                Ok(queued) => reply_queued = queued,
                Err(error) => reply_error = Some(error),
            }
        }
        persistence::save_now_result(self)?;
        Ok(RoutedMessage {
            event_id,
            target_id: target_id.to_owned(),
            reply_queued,
            reply_error,
        })
    }

    /// Исполнитель закончил задачу: ответ возвращается в сессию, откуда она пришла,
    /// и там начинается следующий ход. Номер передачи от возврата не растёт.
    pub(crate) fn return_answer(&mut self, worker_id: &str, session_id: &str) {
        if self.deliver_work(worker_id, session_id) {
            return;
        }
        let Some(session) = self.sidebar.session(worker_id, session_id) else {
            return;
        };
        let (SessionInitiator::Node { .. } | SessionInitiator::Helper, Some(link), false) = (
            &session.initiator,
            session.source.clone(),
            session.status.is_open(),
        ) else {
            return;
        };
        let messages = self
            .sidebar
            .chats
            .get(worker_id)
            .map_or(&[][..], Vec::as_slice);
        let mut own = messages
            .iter()
            .filter(|message| message.session_id.as_deref() == Some(session_id));
        let hop = own
            .clone()
            .find(|message| message.source_id.is_some())
            .map_or(1, |message| message.hop);
        let person = self.sidebar.node_entity(worker_id).is_person();
        let Some(last) = own.rfind(|message| {
            message.source_id.is_none() && (person || message.role == MessageRole::Agent)
        }) else {
            return;
        };
        let answer = Answer {
            text: last.text.clone(),
            event_id: format!("{ANSWER}{}", last.event_id.clone().unwrap_or_default()),
            widgets: transferable_widgets(last.widgets.clone()),
            hop: hop.saturating_sub(1),
        };
        let name = if worker_id == AGENT_ROOT_ID {
            super::super::poly_helper::NAME.to_owned()
        } else {
            let worker = self
                .canvas
                .objects
                .iter()
                .find(|object| object.id == worker_id);
            worker.map_or_else(|| worker_id.to_owned(), |object| object.name.clone())
        };
        let (told_id, told) = (answer.event_id.clone(), answer.text.clone());
        let hop = answer.hop;
        if !self.sidebar.append_answer(&link, worker_id, &name, answer) {
            return;
        }
        if self.sidebar.answers_in_a_row(&link) > MAX_ANSWERS {
            // Агенты могли бы перебрасывать задачу бесконечно и потратить всю подписку.
            self.sidebar.complete_session(
                &link.target_id,
                &link.session_id,
                format!(
                    "Уже {MAX_ANSWERS} ответов подряд разобраны без Вас. Напишите, продолжать ли."
                ),
                unique_id("answers-limit"),
                Vec::new(),
                SessionStatus::Done,
            );
        } else if link.target_id == AGENT_ROOT_ID && self.voice.tell_poly(&told_id, &name, &told) {
            // Звонок ещё идёт: Поли перескажет ответ голосом, писать второй раз не нужно.
            self.sidebar
                .finish_session(&link.target_id, &link.session_id, SessionStatus::Done);
        } else if link.target_id == AGENT_ROOT_ID
            || !self.sidebar.node_entity(&link.target_id).is_person()
        {
            // Ошибка запуска видна в чате.
            let _ = self.queue_node_agent_reply(&link.target_id, hop);
        }
        persistence::save_now(self);
    }

    /// Пересылает текст и доказательства существующего сообщения без секретов и действий.
    pub(crate) fn forward_message_to(
        &mut self,
        source_id: &str,
        message_index: usize,
        target_id: &str,
    ) -> Result<RoutedMessage, String> {
        let message = self
            .sidebar
            .chats
            .get(source_id)
            .and_then(|messages| messages.get(message_index))
            .cloned()
            .ok_or_else(|| "Сообщение для передачи не найдено.".to_owned())?;
        let hop = message.hop.saturating_add(1);
        let result = self.route_node_message(
            source_id,
            None,
            target_id,
            message.text,
            message.widgets,
            hop,
            None,
        )?;
        if let (Some(source_session), Some(session_id)) = (
            message.session_id,
            self.sidebar.session_of_event(target_id, &result.event_id),
        ) {
            self.sidebar.link_session(
                target_id,
                &session_id,
                SessionLink {
                    target_id: source_id.to_owned(),
                    session_id: source_session,
                },
            );
            persistence::save_now(self);
        }
        self.sidebar.forward_message = None;
        Ok(result)
    }
}

pub(crate) fn transferable_widgets(widgets: Vec<ChatWidget>) -> Vec<ChatWidget> {
    widgets
        .into_iter()
        .filter(|widget| {
            matches!(
                widget,
                ChatWidget::Status { .. }
                    | ChatWidget::Image { .. }
                    | ChatWidget::Comparison { .. }
                    | ChatWidget::File { .. }
                    | ChatWidget::Note { .. }
            )
        })
        .collect()
}

pub(crate) fn message_attachment_lines(widgets: &[ChatWidget]) -> Vec<String> {
    transferable_widgets(widgets.to_vec())
        .into_iter()
        .map(|widget| match widget {
            ChatWidget::Status { text } => format!("Статус: {text}"),
            ChatWidget::Image { title, path, alt } => {
                format!("Изображение «{title}»: {path} ({alt})")
            }
            ChatWidget::Comparison {
                title,
                before_path,
                after_path,
            } => format!("Сравнение «{title}»: до {before_path}; после {after_path}"),
            ChatWidget::File {
                title,
                path,
                open_label: _,
            } => format!("Файл «{title}»: {path}"),
            ChatWidget::Note {
                id,
                title,
                text,
                quote,
            } => {
                let what = if quote {
                    "Цитата из заметки"
                } else {
                    "Заметка"
                };
                // Ограда длиннее любой ограды внутри: текст заметки не выдаст себя за сообщение.
                let fence = "`".repeat(
                    text.split(|sign| sign != '`')
                        .map(str::len)
                        .max()
                        .unwrap_or(0)
                        .max(2)
                        + 1,
                );
                let whole = if quote {
                    String::new()
                } else {
                    format!(" (note_id {id}; целиком: read_note)")
                };
                format!("{what} «{title}»{whole}:\n{fence}markdown\n{text}\n{fence}")
            }
            ChatWidget::Secret { .. } | ChatWidget::Actions { .. } | ChatWidget::Change(_) => {
                unreachable!()
            }
        })
        .collect()
}

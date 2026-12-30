//! Жизнь сессии: начало, ветка, продолжение и конец.

use super::*;

impl SidebarState {
    /// Возвращает сессию из архива навсегда: ничего не удаляется.
    pub fn restore_session(&mut self, target_id: &str, session_id: &str) {
        if let Some(session) = self.session_mut(target_id, session_id) {
            session.archived = false;
            session.keep = true;
        }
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
    pub(super) fn empty_session(&self, target_id: &str) -> Option<String> {
        let session = self.chat_sessions(target_id).last()?;
        let used = self.chats.get(target_id).is_some_and(|messages| {
            messages
                .iter()
                .any(|message| message.session_id.as_deref() == Some(&session.id))
        });
        (!used).then(|| session.id.clone())
    }

    /// Сообщение пользователя продолжает открытую сессию Поли и делает её текущей
    /// (последней в списке). Сообщения сотрудников и уведомления попадают в текущую.
    pub(super) fn continue_poly_session(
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
            self.last_talk(AGENT_ROOT_ID)
                .filter(|session| !session.is_apart())
                .map(|session| session.id.clone())
        };
        let id = shown.unwrap_or_else(|| {
            // Поли говорила только на Совещаниях.
            self.start_poly_session();
            self.chat_sessions(AGENT_ROOT_ID)
                .last()
                .map(|session| session.id.clone())
                .unwrap_or_default()
        });
        self.make_current(
            AGENT_ROOT_ID,
            &id,
            from_user.then_some(initiator),
            text,
            widgets,
        );
        if from_user {
            self.viewed_sessions.remove(AGENT_ROOT_ID);
            self.session_list_open = false;
        }
        id
    }

    /// Ставит сессию последней в списке; новое сообщение человека возвращает её в работу.
    pub(super) fn make_current(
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
            SessionInitiator::System
            | SessionInitiator::Meeting { .. }
            | SessionInitiator::Helper => {
                self.chat_sessions(target_id).iter().rev().find(|session| {
                    session.initiator != SessionInitiator::System && !session.is_apart()
                })?
            }
            _ => shown,
        };
        Some(session.id.clone())
    }

    /// Звонок начинается приветствием собеседника, поэтому название сессии
    /// появляется позже — по первым словам человека.
    pub(in super::super) fn name_new_session(
        &mut self,
        target_id: &str,
        session_id: &str,
        text: &str,
    ) {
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
            super::super::state::MessageRole::User,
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
    pub(in super::super) fn begin_session(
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
        let continued = if human {
            None
        } else {
            self.conversation_session(target_id)
        };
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
            self.viewed_sessions
                .insert(target_id.to_owned(), id.clone());
        }
        self.session_list_open = false;
        id
    }

    pub(super) fn push_session(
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
            if session.status == SessionStatus::Done && !session.keep && shown != Some(&session.id)
            {
                session.archived = true;
            }
        }
    }

    /// Куда попадает уведомление без явной сессии: в идущий цикл или в служебную сессию.
    pub(in super::super) fn notice_session(&mut self, target_id: &str, text: &str) -> String {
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

    /// После перезапуска запросы к моделям не продолжаются, кроме тех, что ждут в `waiting`.
    pub fn interrupt_running_sessions(&mut self, waiting: &[String]) -> bool {
        // Процесс ждёт свой Отдел, а работа Отдела продолжится сама или после ответа человека.
        let handed: Vec<SessionLink> = self
            .sessions
            .values()
            .flatten()
            .filter(|session| {
                session.status == SessionStatus::AwaitingHuman || waiting.contains(&session.id)
            })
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
                            && !handed.iter().any(|link| {
                                link.target_id == **target_id && link.session_id == session.id
                            })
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

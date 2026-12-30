//! Ответы и работа внутри сессии.

use super::*;

impl SidebarState {
    /// Вопрос узлу от Polygram в известной сессии.
    pub fn ask_in_session(
        &mut self,
        target_id: &str,
        session_id: &str,
        from: &str,
        text: String,
        event_id: String,
    ) {
        let mut message = SidebarMessage::new(MessageRole::User, text, session_id);
        message.event_id = Some(event_id);
        message.source_id = Some(from.to_owned());
        self.push_message(target_id, message);
    }

    /// Работы узла без разговоров с человеком: дата, задача, исход и начало ответа.
    pub fn last_works(&self, target_id: &str, except: Option<&str>) -> Vec<String> {
        let messages = self.chats.get(target_id).map_or(&[][..], Vec::as_slice);
        self.chat_sessions(target_id)
            .iter()
            .rev()
            .filter(|session| {
                matches!(
                    session.initiator,
                    SessionInitiator::Node { .. }
                        | SessionInitiator::Work { .. }
                        | SessionInitiator::Production
                )
            })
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
                    .rfind(|message| {
                        message.role == MessageRole::Agent
                            && message.session_id.as_deref() == Some(&session.id)
                    })
                    .map(|message| {
                        message
                            .text
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                let answer: String = answer.chars().take(WORK_ANSWER).collect();
                format!(
                    "{} «{}», {outcome}. {answer}",
                    session.started, session.title
                )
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
    pub fn add_usage(
        &mut self,
        target_id: &str,
        session_id: &str,
        usage: Usage,
        plan: bool,
        about: bool,
        known: usize,
    ) {
        if usage.tokens() == 0 {
            return;
        }
        let partial = self.answers(target_id, session_id) > known;
        if let Some(session) = self.session_mut(target_id, session_id) {
            session
                .usage
                .get_or_insert_with(|| SessionUsage {
                    partial,
                    ..Default::default()
                })
                .add(usage, plan, about);
        }
    }

    pub fn answers(&self, target_id: &str, session_id: &str) -> usize {
        self.chats
            .get(target_id)
            .into_iter()
            .flatten()
            .filter(|message| {
                message.role == MessageRole::Agent
                    && message.session_id.as_deref() == Some(session_id)
            })
            .count()
    }

    /// Записывает или снимает вопрос человеку и возвращает прежний.
    pub fn set_approval(
        &mut self,
        target_id: &str,
        session_id: &str,
        approval: Option<Approval>,
    ) -> Option<Approval> {
        let session = self.session_mut(target_id, session_id)?;
        std::mem::replace(&mut session.approval, approval.map(Box::new)).map(|approval| *approval)
    }

    /// На вопрос ответили: вместо кнопок остаётся ответ.
    pub fn answer_widgets(&mut self, target_id: &str, event_id: &str, answer: &str) {
        let messages = self.chats.get_mut(target_id).into_iter().flatten();
        for message in messages.filter(|message| message.event_id.as_deref() == Some(event_id)) {
            message.widgets = vec![ChatWidget::Status {
                text: answer.to_owned(),
            }];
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

    /// Ответ исполнителя приходит в ту сессию, из которой он получил задачу.
    pub fn append_answer(
        &mut self,
        link: &SessionLink,
        source_id: &str,
        source_name: &str,
        answer: Answer,
    ) -> bool {
        let known = self.is_empty_or_known(
            &link.target_id,
            &answer.text,
            &answer.event_id,
            &answer.widgets,
        );
        let human = self.node_entity(&link.target_id).is_person();
        let Some(session) = self
            .session_mut(&link.target_id, &link.session_id)
            .filter(|_| !known)
        else {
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
    pub fn append_helper_task(
        &mut self,
        link: SessionLink,
        task: &str,
        event_id: String,
    ) -> String {
        let session_id = self.push_session(
            AGENT_ROOT_ID,
            SessionInitiator::Helper,
            session_title(task, &[]),
            SessionStatus::Running,
        );
        if let Some(session) = self.session_mut(AGENT_ROOT_ID, &session_id) {
            session.source = Some(link);
        }
        self.ask_in_session(
            AGENT_ROOT_ID,
            &session_id,
            AGENT_ROOT_ID,
            task.to_owned(),
            event_id,
        );
        session_id
    }

    /// Отдел берётся за свой Процесс. Та же работа и следующий связанный Процесс продолжают прежнюю сессию,
    /// новый круг начинается с чистой.
    pub fn append_work(
        &mut self,
        target_id: &str,
        link: SessionLink,
        producers: &[String],
        work: Work,
    ) -> String {
        let messages = self.chats.get(target_id).map_or(&[][..], Vec::as_slice);
        let served = |session: &str| {
            messages.iter().any(|message| {
                message.session_id.as_deref() == Some(session)
                    && message.source_id.as_deref() == Some(&link.target_id)
            })
        };
        let works = || {
            self.chat_sessions(target_id)
                .iter()
                .rev()
                .filter_map(|session| Some((session, session.own_work()?)))
        };
        let same = works()
            .find(|(_, own)| **own == link)
            .map(|(session, _)| session.id.clone());
        let known = same.is_some();
        let chain = || {
            works()
                .next()
                .filter(|(session, own)| {
                    !session.status.is_open()
                        && producers.contains(&own.target_id)
                        && !served(&session.id)
                })
                .map(|(session, _)| session.id.clone())
        };
        let session_id = match same.or_else(chain) {
            Some(id) => {
                self.reopen_session(target_id, &id);
                id
            }
            None => self.push_session(
                target_id,
                SessionInitiator::Work {
                    name: work.name.clone(),
                },
                session_title(&work.name, &[]),
                SessionStatus::Running,
            ),
        };
        let human = self.node_entity(target_id).is_person();
        let source_id = link.target_id.clone();
        if let Some(session) = self.session_mut(target_id, &session_id) {
            session.source = Some(link);
            if human {
                session.status = SessionStatus::AwaitingHuman;
            }
        }
        let text = if known {
            work.text
        } else {
            format!("{}\n{}", work.brief, work.text)
        };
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
        let messages = self
            .chats
            .get(&link.target_id)
            .map_or(&[][..], Vec::as_slice);
        messages
            .iter()
            .rev()
            .filter(|message| {
                message.session_id.as_deref() == Some(&link.session_id)
                    && message.role == MessageRole::User
            })
            .take_while(|message| {
                message
                    .event_id
                    .as_deref()
                    .is_some_and(|id| id.starts_with(ANSWER))
            })
            .count()
    }
}

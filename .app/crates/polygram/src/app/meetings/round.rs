//! Ход обсуждения: кому слово, ответ и итог.

use super::*;

impl PolygramApp {
    pub(super) fn start_round(&mut self, id: &str, to: Option<&str>) {
        let Some(meeting) = self.sidebar.meetings.get(id) else {
            return;
        };
        let asked: Vec<String> = meeting
            .people()
            .into_iter()
            .filter(|node| match to {
                Some(to) => node == to,
                None => meeting.members.contains(node),
            })
            .collect();
        // За любого человека, даже за узел с ролью «Я», отвечает человек: агент его слов не придумывает.
        let people: Vec<(String, String)> = asked
            .iter()
            .filter(|node| !self.is_agent(node))
            .filter_map(|node| Some((node.clone(), self.person_name(node)?)))
            .collect();
        let left: Vec<String> = asked
            .into_iter()
            .filter(|node| self.is_agent(node))
            .collect();
        let solo = to.is_some() || meeting.chair.is_empty() || left.len() < 2;
        let Some(meeting) = self.sidebar.meetings.get_mut(id) else {
            return;
        };
        for (node, name) in people {
            if !meeting.waits_for(&node) {
                meeting.push(&node, &name, LineKind::Waiting, String::new(), Vec::new());
            }
        }
        meeting.device.clear();
        meeting.round = (!left.is_empty()).then(|| Round {
            left,
            solo,
            ..Round::default()
        });
    }

    /// «Остановить»: сказанное остаётся, говорящий замолкает.
    pub(crate) fn stop_round(&mut self, id: &str) {
        self.hush_meeting(id);
        self.skip_turn(id);
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            meeting.round = None;
        }
    }

    pub(super) fn skip_turn(&mut self, id: &str) {
        let Some(meeting) = self.sidebar.meetings.get_mut(id) else {
            return;
        };
        let Some(turn) = meeting.round.as_mut().and_then(|round| round.turn.take()) else {
            return;
        };
        let session = meeting
            .seats
            .get(&turn.node)
            .map(|seat| seat.session.clone())
            .unwrap_or_default();
        self.stop_session(&turn.node, &session);
    }

    /// Останавливает работу одной сессии, какая бы модель её ни вела.
    pub(super) fn stop_session(&mut self, node: &str, session: &str) {
        self.stop_claude_session(node, session);
        self.refuse_step(node, session);
        let cycles = self
            .sidebar
            .session(node, session)
            .map(|session| session.open_cycles.clone())
            .unwrap_or_default();
        for cycle in cycles {
            self.voice.cancel_text_request(&cycle);
            self.sidebar.close_cycle(node, session, &cycle);
        }
        if self
            .sidebar
            .session(node, session)
            .is_some_and(|session| session.status.is_open())
        {
            let event = unique_id("stopped");
            self.sidebar.complete_session(
                node,
                session,
                "Работа остановлена.".to_owned(),
                event,
                Vec::new(),
                SessionStatus::Error,
            );
        }
    }

    pub(crate) fn tick_meetings(&mut self) {
        self.tick_transfer();
        self.tick_meeting_call();
        let active: Vec<String> = self
            .sidebar
            .meetings
            .values()
            .filter(|meeting| meeting.round.is_some())
            .map(|meeting| meeting.id.clone())
            .collect();
        for id in active {
            if self.move_on(&id) {
                persistence::save_now(self);
            }
        }
    }

    /// Один шаг обсуждения. Возвращает `true`, если что-то изменилось.
    pub(super) fn move_on(&mut self, id: &str) -> bool {
        let Some(meeting) = self.sidebar.meetings.get(id) else {
            return false;
        };
        let Some(round) = meeting.round.clone() else {
            return false;
        };
        if let Some(turn) = &round.turn {
            return self.take_answer(id, turn);
        }
        // В звонке следующий готовит слова, пока звучит предыдущий, но не дальше.
        if self.call_is_ahead(id) {
            return false;
        }
        let meeting = meeting.clone();
        let mut left = round.left.clone();
        while !left.is_empty() {
            let node = left.remove(0);
            if self.is_agent(&node) && round.replies < MAX_REPLIES {
                return self.give_word(id, node, Part::Speak, left, round.replies);
            }
        }
        let others = self
            .agents_of(&meeting)
            .into_iter()
            .filter(|node| *node != meeting.chair)
            .count();
        if round.solo || !self.is_agent(&meeting.chair) || others == 0 {
            self.end_round(id);
            return true;
        }
        let part = if round.replies < MAX_REPLIES {
            Part::Lead
        } else {
            Part::Sum
        };
        self.give_word(id, meeting.chair, part, Vec::new(), round.replies)
    }

    pub(super) fn end_round(&mut self, id: &str) {
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            meeting.round = None;
            self.meetings.news.push(id.to_owned());
        }
    }

    /// Собирает для участника всё, чего он ещё не слышал, и запускает его ответ.
    pub(super) fn give_word(
        &mut self,
        id: &str,
        node: String,
        part: Part,
        left: Vec<String>,
        replies: usize,
    ) -> bool {
        let Some(meeting) = self.sidebar.meetings.get(id).cloned() else {
            return false;
        };
        let person = |id: &String| {
            Some(Person {
                id: id.clone(),
                name: self.person_name(id)?,
                human: !self.is_agent(id),
            })
        };
        let Some(me) = person(&node) else {
            self.end_round(id);
            return true;
        };
        let people: Vec<Person> = meeting.people().iter().filter_map(person).collect();
        let choice: Vec<&Person> = people
            .iter()
            .filter(|other| other.id != node && meeting.members.contains(&other.id))
            .collect();
        let seat = meeting.seats.get(&node).cloned().unwrap_or_default();
        let known = self.sidebar.session(&node, &seat.session).is_some();
        let from = meeting
            .messages
            .iter()
            .position(|line| known && line.id == seat.heard)
            .map_or(0, |index| index + 1);
        // Свои слова участник помнит сам. На личный вопрос он отвечает, видя весь разговор.
        let alone = meeting.messages.last().is_some_and(|line| line.to == node);
        let new = if alone {
            meeting.messages.iter().collect()
        } else {
            meeting.messages[from..]
                .iter()
                .filter(|line| !known || line.author != node)
                .collect()
        };
        let user = self.person_name(USER_ROOT_ID).unwrap_or_default();
        let waiting = people
            .iter()
            .filter(|person| person.human && meeting.waits_for(&person.id))
            .collect();
        // Узлы, которые упомянули в разговоре, нужны вместе с их цифрами.
        let mut shown = meeting.people();
        let said = meeting
            .messages
            .iter()
            .rev()
            .take(20)
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let named = said.split('#').skip(1).map(|rest| {
            rest.chars()
                .take_while(|sign| sign.is_alphanumeric())
                .collect::<String>()
        });
        shown.extend(named.filter(|id| !id.is_empty()));
        let text = talk::prompt(&talk::Turn {
            topic: &meeting.topic,
            description: &meeting.description,
            user: &user,
            facts: self.map_facts(&shown),
            waiting,
            me: &me,
            people: &people,
            chair: &self.person_name(&meeting.chair).unwrap_or_default(),
            new,
            part,
            choice,
            left: MAX_REPLIES - replies.min(MAX_REPLIES),
            call: self.in_meeting_call(id),
            direct: meeting.is_direct(),
            introduce: part == Part::Speak && self.introduces(id, &node),
        });
        let session = self
            .sidebar
            .meeting_session(&node, &seat.session, &meeting.topic);
        let asked = unique_id("word");
        self.sidebar
            .ask_in_session(&node, &session, id, text, asked.clone());
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            let heard = meeting
                .messages
                .last()
                .map(|line| line.id.clone())
                .unwrap_or_default();
            meeting.seats.insert(node.clone(), Seat { session, heard });
            if let Some(round) = &mut meeting.round {
                round.left = left;
                round.replies = replies + usize::from(part == Part::Speak);
                round.turn = Some(Turn {
                    node: node.clone(),
                    part,
                    asked,
                });
            }
        }
        // Ошибка запуска закрывает сессию, её заметит следующая проверка.
        let _ = self.queue_node_agent_reply(&node, 0);
        true
    }

    /// Ответ говорящего, когда он готов.
    pub(super) fn take_answer(&mut self, id: &str, turn: &Turn) -> bool {
        let Some(meeting) = self.sidebar.meetings.get(id) else {
            return false;
        };
        let seat = meeting.seats.get(&turn.node).cloned().unwrap_or_default();
        let session = self.sidebar.session(&turn.node, &seat.session);
        if session.is_some_and(|session| session.status.is_open()) {
            self.speak_beginning(id, turn);
            return false;
        }
        let failed = session.is_none_or(|session| session.status == SessionStatus::Error);
        let messages = self
            .sidebar
            .chats
            .get(&turn.node)
            .map_or(&[][..], Vec::as_slice);
        let after = messages
            .iter()
            .rposition(|message| message.event_id.as_deref() == Some(&turn.asked))
            .unwrap_or(messages.len());
        let answer = messages[after..].iter().rfind(|message| {
            message.role == MessageRole::Agent
                && message.session_id.as_deref() == Some(&seat.session)
        });
        let (text, widgets) = answer
            .map(|answer| {
                (
                    answer.text.clone(),
                    transferable_widgets(answer.widgets.clone()),
                )
            })
            .unwrap_or_default();
        let name = self.person_name(&turn.node).unwrap_or_default();
        let choice: Vec<Person> = meeting
            .members
            .iter()
            .filter(|other| **other != turn.node)
            .filter_map(|id| {
                Some(Person {
                    name: self.person_name(id)?,
                    id: id.clone(),
                    human: !self.is_agent(id),
                })
            })
            .collect();
        let text = talk::without_name(&text, &name);
        let Some(meeting) = self.sidebar.meetings.get_mut(id) else {
            return false;
        };
        let Some(round) = &mut meeting.round else {
            return false;
        };
        round.turn = None;
        if failed || text.is_empty() {
            meeting.push(&turn.node, &name, LineKind::Failed, text, Vec::new());
            // Без ведущего обсуждению некому дать слово.
            if turn.part != Part::Speak {
                self.end_round(id);
            }
            self.explain_failure(id);
            return true;
        }
        let mut waits = None;
        let (kind, text) = match turn.part {
            Part::Speak => (LineKind::Speech, text),
            Part::Lead | Part::Sum => match talk::lead(&text, &choice.iter().collect::<Vec<_>>()) {
                Lead::Word(said, node) if turn.part == Part::Lead => {
                    if choice
                        .iter()
                        .any(|person| person.human && person.id == node)
                    {
                        waits = Some(node);
                    } else {
                        round.left = vec![node];
                    }
                    (LineKind::Speech, said)
                }
                // Забытая команда не превращает реплику в итог: его попросят отдельно, и Совещание не зависнет.
                Lead::Unclear(said) if turn.part == Part::Lead => {
                    round.replies = MAX_REPLIES;
                    (LineKind::Speech, said)
                }
                Lead::Word(said, _) | Lead::Summary(said) | Lead::Unclear(said) => {
                    (LineKind::Summary, said)
                }
            },
        };
        if !text.is_empty() {
            let line = meeting.push(&turn.node, &name, kind, text.clone(), widgets);
            let rest = self.unspoken(&turn.asked, &text).to_owned();
            self.speak_line(id, &turn.node, &line, &rest);
            if kind == LineKind::Summary {
                if let Some(who) = self.approves_alone(&turn.node) {
                    let _ = self.approve_summary(id, &line, &who);
                }
            }
        }
        if let Some(person) = waits {
            // Напомнили человеку: обсуждение продолжится с его ответом.
            let name = self.person_name(&person).unwrap_or_default();
            if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
                meeting.push(&person, &name, LineKind::Waiting, String::new(), Vec::new());
            }
            self.end_round(id);
            return true;
        }
        if kind == LineKind::Summary {
            self.end_round(id);
        }
        true
    }

    /// Важный шаг говорящего ждёт кнопки «Разрешить»: вопрос виден прямо в Совещании.
    pub(crate) fn meeting_question(&self, id: &str) -> Option<(String, String, Vec<ChatWidget>)> {
        let meeting = self.sidebar.meetings.get(id)?;
        let turn = meeting.round.as_ref()?.turn.as_ref()?;
        let seat = meeting.seats.get(&turn.node)?;
        self.sidebar
            .session(&turn.node, &seat.session)?
            .approval
            .as_ref()?;
        let messages = self.sidebar.chats.get(&turn.node)?;
        let asked = messages.iter().rfind(|message| {
            message.session_id.as_deref() == Some(&seat.session)
                && message.role == MessageRole::Agent
        })?;
        Some((turn.node.clone(), asked.text.clone(), asked.widgets.clone()))
    }

    /// Что сейчас делает говорящий и часть уже написанного ответа.
    pub(crate) fn meeting_progress(&self, id: &str) -> (Option<String>, Option<String>) {
        let turn = |meeting: &Meeting| {
            Some((meeting.round.as_ref()?.turn.clone()?, meeting.seats.clone()))
        };
        let Some((turn, seats)) = self.sidebar.meetings.get(id).and_then(turn) else {
            return (None, None);
        };
        let session = seats
            .get(&turn.node)
            .map(|seat| seat.session.as_str())
            .unwrap_or_default();
        let activity = self.claude.activity(&turn.node, session);
        let partial = self
            .claude
            .partial_answer(&turn.node, session)
            .or_else(|| self.voice.partial_answer(&turn.node));
        let partial = partial.map(|text| {
            if turn.part == Part::Speak {
                text.to_owned()
            } else {
                talk::visible(text)
            }
        });
        let partial = partial.filter(|text| !text.is_empty());
        (activity, partial)
    }

    pub(crate) fn meeting_target(&self, id: &str) -> Option<SidebarTarget> {
        if id == AGENT_ROOT_ID {
            return Some(SidebarTarget::poly());
        }
        self.canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .and_then(SidebarTarget::from_object)
    }
}

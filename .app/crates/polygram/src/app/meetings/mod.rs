//! Совещание: участники с любого уровня древа обсуждают вопрос человека и друг друга.
//!
//! Каждый участник говорит в собственной сессии своего чата, поэтому его доступ, папка, сервер
//! и кнопка «Разрешить» остаются прежними. Очередь слова и итог ведёт Polygram.
//! Решение описано в `docs/DECISIONS/ADR-022-meetings.md`.

mod approve;
pub(crate) mod call;
mod direct;
mod talk;
pub(crate) mod voices;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::id::unique_id;
use super::node_agents::transferable_widgets;
use super::sidebar::model::{user_display_name, SidebarTarget, AGENT_ROOT_ID, USER_ROOT_ID};
use super::sidebar::sessions::{now_label, SessionStatus};
use super::sidebar::state::{ChatWidget, MessageRole, NodeEntityKind};
use super::sidebar::SidebarState;
use super::{persistence, PolygramApp};
use talk::{Lead, Person};

mod model;
pub use model::*;
mod round;

/// Столько ответов звучит на один вопрос, потом ведущий подводит итог.
pub(crate) const MAX_REPLIES: usize = 12;
const PREFIX: &str = "meeting";

impl SidebarState {
    /// Открывает выбор состава: нового Совещания или уже идущего.
    pub fn pick_meeting(&mut self, id: Option<&str>) {
        self.meeting_draft = Some(match id.and_then(|id| self.meetings.get(id)) {
            Some(meeting) => Draft {
                id: Some(meeting.id.clone()),
                topic: meeting.topic.clone(),
                description: meeting.description.clone(),
                members: meeting.members.clone(),
                chair: meeting.chair.clone(),
                search: String::new(),
            },
            None => Draft {
                chair: AGENT_ROOT_ID.to_owned(),
                ..Draft::default()
            },
        });
        // Участников отмечают в древе, поэтому оно остаётся на экране.
        (self.tree_hidden, self.pinned) = (false, true);
    }

    /// Важный шаг участника ждёт «Разрешить».
    pub fn meeting_waits(&self, meeting: &Meeting) -> bool {
        let turn = meeting.round.as_ref().and_then(|round| round.turn.as_ref());
        let seat = turn.and_then(|turn| Some((&turn.node, meeting.seats.get(&turn.node)?)));
        seat.and_then(|(node, seat)| self.session(node, &seat.session))
            .is_some_and(|session| session.approval.is_some())
    }
}

impl PolygramApp {
    /// Имя участника; удалённый узел именем не называется.
    pub(crate) fn person_name(&self, id: &str) -> Option<String> {
        match id {
            AGENT_ROOT_ID => Some("Поли".to_owned()),
            USER_ROOT_ID => Some(user_display_name(&self.sidebar.user_name).to_owned()),
            _ => self
                .canvas
                .objects
                .iter()
                .find(|object| object.id == id)
                .map(|object| object.name.clone()),
        }
    }

    pub(crate) fn is_agent(&self, id: &str) -> bool {
        id == AGENT_ROOT_ID
            || self.person_name(id).is_some()
                && self.sidebar.node_entity(id) == NodeEntityKind::Agent
    }

    fn agents_of(&self, meeting: &Meeting) -> Vec<String> {
        meeting
            .members
            .iter()
            .filter(|id| self.is_agent(id))
            .cloned()
            .collect()
    }

    /// Почему выбранным составом начать нельзя.
    pub(crate) fn draft_refusal(&self, draft: &Draft) -> Option<String> {
        // Процесс, который выполняет Отдел, своего голоса не имеет.
        let led = draft.members.iter().find_map(|id| {
            Some((
                self.person_name(id)?,
                self.person_name(&self.executor_of(id)?)?,
            ))
        });
        if let Some((process, department)) = led {
            return Some(format!(
                "«{process}» выполняет отдел «{department}». Пригласите сам отдел."
            ));
        }
        let agents = draft.members.iter().filter(|id| self.is_agent(id)).count();
        (agents > MAX_REPLIES)
            .then(|| format!("В Совещании может быть до {MAX_REPLIES} агентов, сейчас {agents}."))
    }

    /// «Начать» и «Готово».
    pub(crate) fn save_draft(&mut self) {
        let Some(draft) = self.sidebar.meeting_draft.take() else {
            return;
        };
        if draft.members.is_empty() || self.draft_refusal(&draft).is_some() {
            self.sidebar.meeting_draft = Some(draft);
            return;
        }
        let id = draft.id.clone().unwrap_or_else(|| unique_id(PREFIX));
        let topic = draft.topic.split_whitespace().collect::<Vec<_>>().join(" ");
        let meeting = self
            .sidebar
            .meetings
            .entry(id.clone())
            .or_insert_with(|| Meeting {
                id: id.clone(),
                ..Meeting::default()
            });
        if !topic.is_empty() {
            meeting.topic = topic;
        } else if meeting.topic.is_empty() {
            meeting.topic = "Совещание".to_owned();
        }
        meeting.description = draft.description.trim().to_owned();
        meeting.members = draft.members;
        meeting.chair = draft.chair;
        let people = meeting.people();
        if let Some(round) = &mut meeting.round {
            round.left.retain(|node| people.contains(node));
        }
        // Говорящего могли убрать из состава.
        let speaker = meeting
            .round
            .as_ref()
            .and_then(|round| round.turn.as_ref())
            .map(|turn| turn.node.clone());
        if speaker.is_some_and(|node| !people.contains(&node)) {
            self.skip_turn(&id);
        }
        self.select_node(&id);
        persistence::save_now(self);
    }

    /// В архиве Совещание молчит и человека не ждёт.
    pub(crate) fn archive_meeting(&mut self, id: &str, archived: bool) {
        if archived {
            self.quiet_meeting(id);
        }
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            meeting.archived = archived;
        }
        persistence::save_now(self);
    }

    /// Удаляет разговор насовсем. Сессии участников остаются в их чатах.
    pub(crate) fn delete_meeting(&mut self, id: &str) {
        self.quiet_meeting(id);
        self.sidebar.meetings.remove(id);
        if self.sidebar.selected_tree.as_deref() == Some(id) {
            self.sidebar.selected_tree = None;
        }
        persistence::save_now(self);
    }

    fn quiet_meeting(&mut self, id: &str) {
        if self.in_meeting_call(id) {
            self.end_meeting_call();
        }
        self.stop_round(id);
        self.sidebar.unread.remove(id);
        self.sidebar.confirm_meeting_delete = None;
    }

    /// Слово человека прерывает спор и начинает новый круг.
    pub(crate) fn say_in_meeting(&mut self, id: &str, text: &str, to: Option<&str>) {
        let text = text.trim();
        if text.is_empty() || !self.sidebar.meetings.contains_key(id) {
            return;
        }
        self.stop_round(id);
        let name = self.person_name(USER_ROOT_ID).unwrap_or_default();
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            meeting.push(
                USER_ROOT_ID,
                &name,
                LineKind::Speech,
                text.to_owned(),
                Vec::new(),
            );
            // Разговор продолжился: ему место в общем списке.
            meeting.archived = false;
            if let (Some(line), Some(to)) = (meeting.messages.last_mut(), to) {
                line.to = to.to_owned();
            }
        }
        self.start_round(id, to);
        persistence::save_now(self);
    }

    /// Ведущего меняют, пока участники не начали говорить.
    pub(crate) fn set_chair(&mut self, id: &str, chair: String) {
        let Some(meeting) = self
            .sidebar
            .meetings
            .get_mut(id)
            .filter(|meeting| meeting.is_fresh())
        else {
            return;
        };
        let alone = meeting
            .messages
            .last()
            .is_some_and(|line| !line.to.is_empty());
        if let Some(round) = &mut meeting.round {
            round.solo = alone || chair.is_empty();
        }
        meeting.chair = chair;
        persistence::save_now(self);
    }

    /// Узел перетащили в разговор: он становится участником.
    pub(crate) fn invite(&mut self, id: &str, node: &str) {
        self.sidebar.pick_meeting(Some(id));
        if let Some(draft) = &mut self.sidebar.meeting_draft {
            if !draft.members.iter().any(|member| member == node) {
                draft.members.push(node.to_owned());
            }
        }
        self.save_draft();
    }

    /// Ответ другого человека вписывает пользователь. Участники на него откликаются.
    pub(crate) fn answer_for_person(&mut self, id: &str, node: &str, text: &str) {
        let Some(name) = self.person_name(node).filter(|_| !text.trim().is_empty()) else {
            return;
        };
        let Some(meeting) = self.sidebar.meetings.get_mut(id) else {
            return;
        };
        meeting.push(
            node,
            &name,
            LineKind::Speech,
            text.trim().to_owned(),
            Vec::new(),
        );
        if meeting.round.is_none() && !meeting.chair.is_empty() {
            let meeting = meeting.clone();
            let agents = self.agents_of(&meeting);
            let round = match agents.len() {
                0 => None,
                1 => Some(Round {
                    left: agents,
                    solo: true,
                    ..Round::default()
                }),
                _ => Some(Round::default()),
            };
            if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
                meeting.round = round;
            }
        }
        persistence::save_now(self);
    }
}

#[cfg(test)]
mod tests;

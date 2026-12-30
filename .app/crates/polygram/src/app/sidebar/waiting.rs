//! Кто ждёт человека: красная точка у узла, общее число над древом и переход к следующему.

use super::{
    sessions::{SessionLink, SessionStatus},
    state::{NodeEntityKind, SidebarState},
};
use crate::app::PolygramApp;

/// Место, где без человека дальше не пойдёт.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Wait {
    Chat(SessionLink),
    Meeting(String),
}

impl SidebarState {
    /// Узлу нужен человек: ответить агенту или принять результат.
    pub(crate) fn waits_for_me(&self, owner: &str) -> bool {
        self.asks_me(owner) || self.open_cards(owner).next().is_some()
    }

    /// Агент этого узла остановился и ждёт человека.
    pub(crate) fn asks_me(&self, owner: &str) -> bool {
        self.node_configs
            .get(owner)
            .is_none_or(|config| config.entity != NodeEntityKind::Human)
            && self
                .sessions
                .get(owner)
                .into_iter()
                .flatten()
                .any(|session| session.status == SessionStatus::AwaitingHuman)
    }

    /// Каждый ждущий чат и каждое ждущее Совещание по одному разу.
    pub(super) fn waiting(&self) -> Vec<Wait> {
        let mut found = Vec::new();
        for (owner, sessions) in self
            .sessions
            .iter()
            .filter(|(owner, _)| self.asks_me(owner))
        {
            for session in sessions
                .iter()
                .filter(|session| session.status == SessionStatus::AwaitingHuman)
            {
                let meeting = self.meetings.values().find(|meeting| {
                    meeting
                        .seats
                        .get(owner)
                        .is_some_and(|seat| seat.session == session.id)
                });
                found.push(match meeting {
                    Some(meeting) => Wait::Meeting(meeting.id.clone()),
                    None => Wait::Chat(SessionLink {
                        target_id: owner.clone(),
                        session_id: session.id.clone(),
                    }),
                });
            }
        }
        for owner in self.chats.keys() {
            for (_, message, _) in self.open_cards(owner) {
                found.push(Wait::Chat(SessionLink {
                    target_id: owner.clone(),
                    session_id: message.session_id.clone().unwrap_or_default(),
                }));
            }
        }
        let mut waiting: Vec<Wait> = Vec::new();
        for wait in found {
            if !waiting.contains(&wait) {
                waiting.push(wait);
            }
        }
        waiting
    }

    fn is_open(&self, wait: &Wait) -> bool {
        let selected = self.selected_tree.as_deref();
        match wait {
            Wait::Chat(link) => {
                selected == Some(&link.target_id)
                    && self
                        .shown_session(&link.target_id)
                        .is_some_and(|session| session.id == link.session_id)
            }
            Wait::Meeting(id) => selected == Some(id),
        }
    }
}

impl PolygramApp {
    /// Открывает того, кто ждёт человека; повторное нажатие ведёт к следующему.
    pub(super) fn open_next_waiting(&mut self) {
        let waiting = self.sidebar.waiting();
        let next = waiting
            .iter()
            .position(|wait| self.sidebar.is_open(wait))
            .map_or(0, |now| (now + 1) % waiting.len());
        match waiting.into_iter().nth(next) {
            Some(Wait::Chat(link)) => self.open_session(&link),
            Some(Wait::Meeting(id)) => self.select_node(&id),
            None => return,
        }
        self.sidebar.pinned = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sidebar::{model::AGENT_ROOT_ID, state::MessageRole};
    use crate::app::test_support::test_app;

    #[test]
    fn the_number_leads_to_everyone_who_waits() {
        let (mut app, directory) = test_app("waiting");
        for id in ["a", "b", "c"] {
            app.apply_cmd(polygram_core::Command::AddObject {
                id: Some(id.to_owned()),
                name: id.to_owned(),
                kind: polygram_core::NodeKind::Process,
                author: None,
                at: None,
                parent: None,
                direction: None,
                icon: None,
                description: None,
            });
            let mut config = app.sidebar.node_config(id);
            config.entity = NodeEntityKind::Agent;
            app.sidebar.set_node_config(id, config);
        }
        app.open_next_waiting();
        assert!(
            app.sidebar.waiting().is_empty(),
            "никто не ждёт — нажатие ничего не меняет"
        );
        for id in ["a", AGENT_ROOT_ID, "b"] {
            app.sidebar.append_widget_message_once(
                id,
                MessageRole::User,
                "Сделай".to_owned(),
                format!("ask-{id}"),
                Vec::new(),
            );
            let session = app
                .sidebar
                .session_of_event(id, &format!("ask-{id}"))
                .unwrap();
            app.sidebar
                .finish_session(id, &session, SessionStatus::AwaitingHuman);
        }
        assert_eq!(app.sidebar.waiting().len(), 3);
        let mut seen = Vec::new();
        for _ in 0..4 {
            app.open_next_waiting();
            seen.push(app.sidebar.selected_tree.clone().unwrap());
        }
        // Чат Поли уже открыт, поэтому первым идёт следующий за ним.
        assert_eq!(
            seen,
            ["b", "a", AGENT_ROOT_ID, "b"],
            "по кругу, никого не пропуская"
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

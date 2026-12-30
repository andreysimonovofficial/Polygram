//! Перенос переписки из карт прежних версий.

use super::*;

impl SidebarState {
    /// Собирает прежние сообщения без сессии в архивную «Историю до сессий».
    pub(in super::super) fn migrate_legacy_messages(&mut self) -> bool {
        let targets: Vec<String> = self
            .chats
            .iter()
            .filter(|(_, messages)| has_unassigned(messages))
            .map(|(id, _)| id.clone())
            .collect();
        for target_id in &targets {
            let human = target_id != AGENT_ROOT_ID && self.node_entity(target_id).is_person();
            let id = format!("legacy-{target_id}");
            let mut waiting = false;
            if let Some(messages) = self.chats.get_mut(target_id) {
                for message in messages
                    .iter_mut()
                    .filter(|message| message.session_id.is_none())
                {
                    message.session_id = Some(id.clone());
                    waiting = human && message.role == MessageRole::User;
                }
            }
            if self.session(target_id, &id).is_none() {
                self.sessions.entry(target_id.clone()).or_default().insert(
                    0,
                    ChatSession {
                        id,
                        number: 0,
                        title: LEGACY_TITLE.to_owned(),
                        initiator: SessionInitiator::Legacy,
                        // Неотвеченный вопрос человеку не должен потеряться в архиве.
                        status: if waiting {
                            SessionStatus::AwaitingHuman
                        } else {
                            SessionStatus::Done
                        },
                        started: String::new(),
                        finished: None,
                        cycle_id: None,
                        open_cycles: Vec::new(),
                        source: None,
                        branch: None,
                        claude: None,
                        usage: None,
                        seen_state: String::new(),
                        approval: None,
                        outside: false,
                        archived: !waiting,
                        keep: false,
                        device: String::new(),
                    },
                );
            }
        }
        !targets.is_empty()
    }

    /// Нумерует сессии из файлов, где номеров ещё не было.
    pub(in super::super) fn number_sessions(&mut self) {
        for sessions in self.sessions.values_mut() {
            let mut last = last_number(sessions);
            for session in sessions.iter_mut().filter(|session| session.number == 0) {
                last += 1;
                session.number = last;
            }
        }
    }
}

pub(super) fn last_number(sessions: &[ChatSession]) -> u32 {
    sessions
        .iter()
        .map(|session| session.number)
        .max()
        .unwrap_or_default()
}

pub(super) fn has_unassigned(messages: &[SidebarMessage]) -> bool {
    messages.iter().any(|message| message.session_id.is_none())
}

impl SidebarSnapshot {
    /// В снимке есть переписка, ещё не разложенная по сессиям.
    pub fn needs_session_migration(&self) -> bool {
        self.chats.values().any(|messages| has_unassigned(messages))
    }
}

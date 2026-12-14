//! Состояние Sidebar и сериализуемый снимок для рабочего пространства.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use super::model::AGENT_ROOT_ID;

fn default_true() -> bool {
    true
}

fn default_expanded() -> BTreeSet<String> {
    BTreeSet::from([AGENT_ROOT_ID.to_owned()])
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    User,
    Agent,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SidebarMessage {
    pub role: MessageRole,
    pub text: String,
    pub time: String,
}

#[derive(Clone, Debug)]
struct PendingReply {
    process_id: String,
    process_name: String,
    due: Instant,
}

/// Сохраняемая часть Sidebar; новые поля имеют значения по умолчанию для старых файлов.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct SidebarSnapshot {
    #[serde(default = "default_true")]
    pub tree_visible: bool,
    pub selected_tree: Option<String>,
    pub selected_process: Option<String>,
    #[serde(default = "default_expanded")]
    pub expanded: BTreeSet<String>,
    #[serde(default = "default_true")]
    pub execution_open: bool,
    #[serde(default = "default_true")]
    pub proof_open: bool,
    pub descriptions: BTreeMap<String, String>,
    pub chats: BTreeMap<String, Vec<SidebarMessage>>,
}

impl Default for SidebarSnapshot {
    fn default() -> Self {
        Self {
            tree_visible: true,
            selected_tree: None,
            selected_process: None,
            expanded: default_expanded(),
            execution_open: true,
            proof_open: true,
            descriptions: BTreeMap::new(),
            chats: BTreeMap::new(),
        }
    }
}

/// Полное состояние Sidebar, включая временные поля редактирования и ввода.
pub struct SidebarState {
    pub tree_visible: bool,
    pub selected_tree: Option<String>,
    pub selected_process: Option<String>,
    pub expanded: BTreeSet<String>,
    pub query: String,
    pub execution_open: bool,
    pub proof_open: bool,
    pub descriptions: BTreeMap<String, String>,
    pub chats: BTreeMap<String, Vec<SidebarMessage>>,
    pub editing_description: bool,
    pub description_input: String,
    pub composer: String,
    pending_replies: VecDeque<PendingReply>,
}

impl Default for SidebarState {
    fn default() -> Self {
        Self {
            tree_visible: true,
            selected_tree: None,
            selected_process: None,
            expanded: default_expanded(),
            query: String::new(),
            execution_open: true,
            proof_open: true,
            descriptions: BTreeMap::new(),
            chats: BTreeMap::new(),
            editing_description: false,
            description_input: String::new(),
            composer: String::new(),
            pending_replies: VecDeque::new(),
        }
    }
}

impl SidebarState {
    pub fn select_process(&mut self, process_id: String) {
        if self.selected_process.as_deref() == Some(process_id.as_str()) {
            self.selected_tree = Some(process_id);
            return;
        }
        self.selected_tree = Some(process_id.clone());
        self.selected_process = Some(process_id);
        self.editing_description = false;
        self.description_input.clear();
        self.composer.clear();
    }

    pub fn begin_description_edit(&mut self, process_id: &str) {
        self.description_input = self
            .descriptions
            .get(process_id)
            .cloned()
            .unwrap_or_default();
        self.editing_description = true;
    }

    pub fn save_description(&mut self, process_id: &str) {
        let description = self.description_input.trim().to_owned();
        if description.is_empty() {
            self.descriptions.remove(process_id);
        } else {
            self.descriptions.insert(process_id.to_owned(), description);
        }
        self.editing_description = false;
        self.description_input.clear();
    }

    /// Добавить сообщение пользователя и локальный ответ референса через 250 мс.
    pub fn send_message(&mut self, process_id: &str, process_name: &str) -> bool {
        let text = self.composer.trim().to_owned();
        if text.is_empty() {
            return false;
        }
        self.chats
            .entry(process_id.to_owned())
            .or_default()
            .push(SidebarMessage {
                role: MessageRole::User,
                text,
                time: "сейчас".to_owned(),
            });
        self.composer.clear();
        self.pending_replies.push_back(PendingReply {
            process_id: process_id.to_owned(),
            process_name: process_name.to_owned(),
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
            self.chats
                .entry(pending.process_id)
                .or_default()
                .push(SidebarMessage {
                    role: MessageRole::Agent,
                    text: format!(
                        "Принял запрос. Продолжаю мониторинг процесса «{}» и обновляю лог.",
                        pending.process_name
                    ),
                    time: "сейчас".to_owned(),
                });
            changed = true;
        }
        changed
    }

    pub fn has_pending_replies(&self) -> bool {
        !self.pending_replies.is_empty()
    }

    pub fn snapshot(&self) -> SidebarSnapshot {
        SidebarSnapshot {
            tree_visible: self.tree_visible,
            selected_tree: self.selected_tree.clone(),
            selected_process: self.selected_process.clone(),
            expanded: self.expanded.clone(),
            execution_open: self.execution_open,
            proof_open: self.proof_open,
            descriptions: self.descriptions.clone(),
            chats: self.chats.clone(),
        }
    }

    pub fn restore(&mut self, snapshot: SidebarSnapshot) {
        self.tree_visible = snapshot.tree_visible;
        self.selected_tree = snapshot.selected_tree;
        self.selected_process = snapshot.selected_process;
        self.expanded = snapshot.expanded;
        self.execution_open = snapshot.execution_open;
        self.proof_open = snapshot.proof_open;
        self.descriptions = snapshot.descriptions;
        self.chats = snapshot.chats;
        self.query.clear();
        self.editing_description = false;
        self.description_input.clear();
        self.composer.clear();
        self.pending_replies.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_defaults_match_open_reference_sidebar() {
        let snapshot: SidebarSnapshot = serde_json::from_str("{}").expect("default snapshot");
        assert!(snapshot.tree_visible);
        assert!(snapshot.execution_open);
        assert!(snapshot.proof_open);
        assert!(snapshot.expanded.contains(AGENT_ROOT_ID));
        assert!(snapshot.selected_process.is_none());
    }

    #[test]
    fn description_edit_saves_trimmed_text_and_removes_empty_value() {
        let mut state = SidebarState::default();
        state.begin_description_edit("205");
        state.description_input = "  Заготовка древесины  ".to_owned();
        state.save_description("205");
        assert_eq!(state.descriptions["205"], "Заготовка древесины");
        state.begin_description_edit("205");
        state.description_input = "   ".to_owned();
        state.save_description("205");
        assert!(!state.descriptions.contains_key("205"));
    }

    #[test]
    fn sending_message_preserves_user_text_and_schedules_reference_reply() {
        let mut state = SidebarState::default();
        state.composer = " Какой прогресс? ".to_owned();
        assert!(state.send_message("205", "Рубка леса"));
        assert!(state.composer.is_empty());
        assert_eq!(state.chats["205"][0].text, "Какой прогресс?");
        assert!(!state.tick_pending_replies());
        state.pending_replies[0].due = Instant::now() - Duration::from_millis(1);
        assert!(state.tick_pending_replies());
        let messages = &state.chats["205"];
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].role, MessageRole::Agent);
        assert!(messages[1].text.contains("Рубка леса"));
    }
}

//! Состояние Sidebar и сериализуемый снимок для рабочего пространства.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use super::{evidence::Evidence, model::AGENT_ROOT_ID};

fn default_true() -> bool {
    true
}

fn default_expanded() -> BTreeSet<String> {
    BTreeSet::from([AGENT_ROOT_ID.to_owned()])
}

fn default_selected_tree() -> Option<String> {
    Some(AGENT_ROOT_ID.to_owned())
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
    target_id: String,
    target_name: String,
    due: Instant,
}

/// Сохраняемая часть Sidebar; новые поля имеют значения по умолчанию для старых файлов.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct SidebarSnapshot {
    #[serde(default = "default_true")]
    pub tree_visible: bool,
    #[serde(default = "default_selected_tree")]
    pub selected_tree: Option<String>,
    /// Прежнее поле сохраняется для чтения workspace первой версии Sidebar.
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
            selected_tree: default_selected_tree(),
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
    pub expanded: BTreeSet<String>,
    pub query: String,
    pub execution_open: bool,
    pub proof_open: bool,
    pub descriptions: BTreeMap<String, String>,
    pub chats: BTreeMap<String, Vec<SidebarMessage>>,
    pub editing_description: bool,
    pub description_input: String,
    pub composer: String,
    pub settings_target: Option<String>,
    evidence: BTreeMap<String, Vec<Evidence>>,
    pending_replies: VecDeque<PendingReply>,
}

impl Default for SidebarState {
    fn default() -> Self {
        Self {
            tree_visible: true,
            selected_tree: default_selected_tree(),
            expanded: default_expanded(),
            query: String::new(),
            execution_open: true,
            proof_open: true,
            descriptions: BTreeMap::new(),
            chats: BTreeMap::new(),
            editing_description: false,
            description_input: String::new(),
            composer: String::new(),
            settings_target: None,
            evidence: BTreeMap::new(),
            pending_replies: VecDeque::new(),
        }
    }
}

impl SidebarState {
    pub fn select_target(&mut self, target_id: String) {
        if self.selected_tree.as_deref() == Some(target_id.as_str()) {
            return;
        }
        self.selected_tree = Some(target_id);
        self.editing_description = false;
        self.description_input.clear();
        self.composer.clear();
    }

    pub fn select_poly(&mut self) {
        self.select_target(AGENT_ROOT_ID.to_owned());
    }

    pub fn open_settings(&mut self, target_id: String) {
        self.settings_target = Some(target_id);
    }

    pub fn close_settings(&mut self) {
        self.settings_target = None;
    }

    pub fn begin_description_edit(&mut self, target_id: &str) {
        self.description_input = self
            .descriptions
            .get(target_id)
            .cloned()
            .unwrap_or_default();
        self.editing_description = true;
    }

    pub fn save_description(&mut self, target_id: &str) {
        let description = self.description_input.trim().to_owned();
        if description.is_empty() {
            self.descriptions.remove(target_id);
        } else {
            self.descriptions.insert(target_id.to_owned(), description);
        }
        self.editing_description = false;
        self.description_input.clear();
    }

    /// Добавить сообщение и краткую локальную активность агента на 250 мс.
    pub fn send_message(&mut self, target_id: &str, target_name: &str) -> bool {
        let text = self.composer.trim().to_owned();
        if text.is_empty() {
            return false;
        }
        self.chats
            .entry(target_id.to_owned())
            .or_default()
            .push(SidebarMessage {
                role: MessageRole::User,
                text,
                time: "сейчас".to_owned(),
            });
        self.composer.clear();
        self.evidence.remove(target_id);
        self.pending_replies.push_back(PendingReply {
            target_id: target_id.to_owned(),
            target_name: target_name.to_owned(),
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
                .entry(pending.target_id)
                .or_default()
                .push(SidebarMessage {
                    role: MessageRole::Agent,
                    text: format!("Запрос для «{}» сохранён в чате.", pending.target_name),
                    time: "сейчас".to_owned(),
                });
            changed = true;
        }
        changed
    }

    pub fn has_pending_replies(&self) -> bool {
        !self.pending_replies.is_empty()
    }

    pub fn agent_is_active(&self, target_id: &str) -> bool {
        self.pending_replies
            .iter()
            .any(|pending| pending.target_id == target_id)
    }

    #[allow(dead_code)] // Точка подключения реальных событий выполнения агента.
    pub fn set_evidence(&mut self, target_id: &str, evidence: Vec<Evidence>) {
        self.evidence.insert(target_id.to_owned(), evidence);
    }

    pub fn current_evidence(&self, target_id: &str) -> Option<&Evidence> {
        self.evidence.get(target_id).and_then(|items| items.last())
    }

    pub fn snapshot(&self) -> SidebarSnapshot {
        SidebarSnapshot {
            tree_visible: true,
            selected_tree: self.selected_tree.clone(),
            selected_process: self.selected_tree.clone().filter(|id| id != AGENT_ROOT_ID),
            expanded: self.expanded.clone(),
            execution_open: self.execution_open,
            proof_open: self.proof_open,
            descriptions: self.descriptions.clone(),
            chats: self.chats.clone(),
        }
    }

    pub fn restore(&mut self, snapshot: SidebarSnapshot) {
        self.tree_visible = true;
        self.selected_tree = snapshot
            .selected_tree
            .or(snapshot.selected_process)
            .or_else(default_selected_tree);
        self.expanded = snapshot.expanded;
        self.execution_open = snapshot.execution_open;
        self.proof_open = snapshot.proof_open;
        self.descriptions = snapshot.descriptions;
        self.chats = snapshot.chats;
        self.query.clear();
        self.editing_description = false;
        self.description_input.clear();
        self.composer.clear();
        self.settings_target = None;
        self.evidence.clear();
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
        assert_eq!(snapshot.selected_tree.as_deref(), Some(AGENT_ROOT_ID));
    }

    #[test]
    fn legacy_process_selection_is_read_once() {
        let snapshot: SidebarSnapshot =
            serde_json::from_str(r#"{"selected_tree":null,"selected_process":"205"}"#)
                .expect("legacy snapshot");
        let mut state = SidebarState::default();
        state.restore(snapshot);
        assert_eq!(state.selected_tree.as_deref(), Some("205"));
    }

    #[test]
    fn selection_and_settings_follow_tree_target() {
        let mut state = SidebarState::default();
        state.select_target("12".to_owned());
        state.open_settings("12".to_owned());
        assert_eq!(state.selected_tree.as_deref(), Some("12"));
        assert_eq!(state.settings_target.as_deref(), Some("12"));
        state.select_poly();
        assert_eq!(state.selected_tree.as_deref(), Some(AGENT_ROOT_ID));
        assert!(state.composer.is_empty());
        state.close_settings();
        assert_eq!(state.settings_target, None);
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
    fn latest_typed_evidence_is_selected_for_display() {
        let mut state = SidebarState::default();
        state.set_evidence(
            "205",
            vec![
                Evidence::Text {
                    title: "Черновик".to_owned(),
                    body: "Первый результат".to_owned(),
                },
                Evidence::Link {
                    title: "Итог".to_owned(),
                    url: "https://example.com/result".to_owned(),
                },
            ],
        );
        assert_eq!(
            state.current_evidence("205").map(Evidence::kind_name),
            Some("link")
        );
    }

    #[test]
    fn sending_message_preserves_user_text_and_marks_short_activity() {
        let mut state = SidebarState::default();
        state.composer = " Какой прогресс? ".to_owned();
        assert!(state.send_message("205", "Рубка леса"));
        assert!(state.composer.is_empty());
        assert!(state.agent_is_active("205"));
        assert!(!state.agent_is_active(AGENT_ROOT_ID));
        assert_eq!(state.chats["205"][0].text, "Какой прогресс?");
        assert!(!state.tick_pending_replies());
        state.pending_replies[0].due = Instant::now() - Duration::from_millis(1);
        assert!(state.tick_pending_replies());
        assert!(!state.agent_is_active("205"));
        let messages = &state.chats["205"];
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].role, MessageRole::Agent);
        assert!(messages[1].text.contains("Рубка леса"));
    }
}

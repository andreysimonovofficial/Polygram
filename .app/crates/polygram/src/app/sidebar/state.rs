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

fn default_tree_width() -> f32 {
    280.0
}

fn default_process_width() -> f32 {
    400.0
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    User,
    Agent,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatActionKind {
    StartEnterprise { enterprise_id: String },
    TourEnterprise { enterprise_id: String },
    ChooseFolder { enterprise_id: String },
    RetryProcess { process_id: String },
    OpenPath { path: String },
    SaveSecret { target_id: String, provider: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ChatAction {
    pub id: String,
    pub label: String,
    pub kind: ChatActionKind,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatWidget {
    Status {
        text: String,
    },
    Image {
        title: String,
        path: String,
        alt: String,
    },
    Comparison {
        title: String,
        before_path: String,
        after_path: String,
    },
    File {
        title: String,
        path: String,
        open_label: String,
    },
    Secret {
        title: String,
        provider: String,
        configured: bool,
    },
    Actions {
        actions: Vec<ChatAction>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SidebarMessage {
    pub role: MessageRole,
    pub text: String,
    pub time: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widgets: Vec<ChatWidget>,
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
    #[serde(default = "default_true")]
    pub process_visible: bool,
    /// Закрепление отключает автоскрытие; прежние visible-поля оставлены для downgrade.
    #[serde(default)]
    pub pinned: bool,
    #[serde(default = "default_tree_width")]
    pub tree_width: f32,
    #[serde(default = "default_process_width")]
    pub process_width: f32,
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
    /// Legacy-копия только для миграции в Engine; новые снимки её не содержат.
    #[serde(default, skip_serializing)]
    pub descriptions: BTreeMap<String, String>,
    pub chats: BTreeMap<String, Vec<SidebarMessage>>,
}

impl Default for SidebarSnapshot {
    fn default() -> Self {
        Self {
            tree_visible: true,
            process_visible: true,
            pinned: false,
            tree_width: default_tree_width(),
            process_width: default_process_width(),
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
    pub pinned: bool,
    pub tree_width: f32,
    pub process_width: f32,
    pub tree_preview: bool,
    pub process_preview: bool,
    pub selected_tree: Option<String>,
    pub expanded: BTreeSet<String>,
    pub query: String,
    pub execution_open: bool,
    pub proof_open: bool,
    pub chats: BTreeMap<String, Vec<SidebarMessage>>,
    pub editing_description: bool,
    pub description_input: String,
    pub composer: String,
    /// Временный ввод нового секрета; никогда не входит в снимок.
    pub secret_inputs: BTreeMap<String, String>,
    pub image_cache: super::chat_image::ImageCache,
    pub settings_target: Option<String>,
    evidence: BTreeMap<String, Vec<Evidence>>,
    pending_replies: VecDeque<PendingReply>,
}

impl Default for SidebarState {
    fn default() -> Self {
        Self {
            pinned: false,
            tree_width: default_tree_width(),
            process_width: default_process_width(),
            tree_preview: false,
            process_preview: false,
            selected_tree: default_selected_tree(),
            expanded: default_expanded(),
            query: String::new(),
            execution_open: true,
            proof_open: true,
            chats: BTreeMap::new(),
            editing_description: false,
            description_input: String::new(),
            composer: String::new(),
            secret_inputs: BTreeMap::new(),
            image_cache: super::chat_image::ImageCache::default(),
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

    pub fn begin_description_edit(&mut self, current_text: &str) {
        self.description_input = current_text.to_owned();
        self.editing_description = true;
    }

    /// Завершает черновик и возвращает текст для durable-команды Engine.
    pub fn save_description(&mut self) -> String {
        let description = self.description_input.trim().to_owned();
        self.editing_description = false;
        self.description_input.clear();
        description
    }

    /// Добавляет финальное сообщение один раз по стабильному ID события.
    pub fn append_message_once(
        &mut self,
        target_id: &str,
        role: MessageRole,
        text: String,
        event_id: String,
    ) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        let messages = self.chats.entry(target_id.to_owned()).or_default();
        if messages
            .iter()
            .any(|message| message.event_id.as_deref() == Some(event_id.as_str()))
        {
            return false;
        }
        messages.push(SidebarMessage {
            role,
            text: text.trim().to_owned(),
            time: "сейчас".to_owned(),
            event_id: Some(event_id),
            widgets: Vec::new(),
        });
        true
    }

    /// Добавляет сохраняемое сообщение с универсальными виджетами ровно один раз.
    pub fn append_widget_message_once(
        &mut self,
        target_id: &str,
        role: MessageRole,
        text: String,
        event_id: String,
        widgets: Vec<ChatWidget>,
    ) -> bool {
        if !self.append_message_once(target_id, role, text, event_id) {
            return false;
        }
        if let Some(message) = self
            .chats
            .get_mut(target_id)
            .and_then(|messages| messages.last_mut())
        {
            message.widgets = widgets;
        }
        true
    }

    /// Превращает финальный голосовой turn в обычные сообщения user/agent.
    pub fn append_voice_turn(
        &mut self,
        event_id: &str,
        heard: &str,
        response: &str,
        error: &str,
    ) -> bool {
        let mut changed = self.append_message_once(
            AGENT_ROOT_ID,
            MessageRole::User,
            heard.to_owned(),
            format!("{event_id}:user"),
        );
        let agent_text = if error.trim().is_empty() {
            response.to_owned()
        } else {
            format!("Не удалось выполнить поручение: {error}")
        };
        changed |= self.append_message_once(
            AGENT_ROOT_ID,
            MessageRole::Agent,
            agent_text,
            format!("{event_id}:agent"),
        );
        changed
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
                event_id: None,
                widgets: Vec::new(),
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
                    event_id: None,
                    widgets: Vec::new(),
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

    /// При неактивном Pin показывает панели только при наведении на левый край или сам Sidebar.
    pub fn update_hover_previews(&mut self, pointer: Option<egui::Pos2>) {
        if self.pinned {
            self.tree_preview = false;
            self.process_preview = false;
            return;
        }
        let Some(pointer) = pointer else {
            self.tree_preview = false;
            self.process_preview = false;
            return;
        };
        let tree_present = self.tree_preview;
        let tree_right = if tree_present { self.tree_width } else { 0.0 };
        if !self.tree_preview && (0.0..=12.0).contains(&pointer.x) {
            self.tree_preview = true;
            self.process_preview = true;
        }
        if !self.process_preview && tree_present && (pointer.x - tree_right).abs() <= 10.0 {
            self.process_preview = true;
        }

        let expanded_right = (if self.tree_preview {
            self.tree_width
        } else {
            0.0
        }) + (if self.process_preview {
            self.process_width
        } else {
            0.0
        });
        let on_sidebar = (0.0..=expanded_right + 8.0).contains(&pointer.x);
        if !on_sidebar {
            self.tree_preview = false;
            self.process_preview = false;
        }
    }

    pub fn snapshot(&self) -> SidebarSnapshot {
        SidebarSnapshot {
            tree_visible: true,
            process_visible: true,
            pinned: self.pinned,
            tree_width: self.tree_width,
            process_width: self.process_width,
            selected_tree: self.selected_tree.clone(),
            selected_process: self.selected_tree.clone().filter(|id| id != AGENT_ROOT_ID),
            expanded: self.expanded.clone(),
            execution_open: self.execution_open,
            proof_open: self.proof_open,
            descriptions: BTreeMap::new(),
            chats: self.chats.clone(),
        }
    }

    pub fn restore(&mut self, snapshot: SidebarSnapshot) {
        self.pinned = snapshot.pinned;
        self.tree_width = snapshot.tree_width.clamp(160.0, 640.0);
        self.process_width = snapshot.process_width.clamp(320.0, 720.0);
        self.tree_preview = false;
        self.process_preview = false;
        self.selected_tree = snapshot
            .selected_tree
            .or(snapshot.selected_process)
            .or_else(default_selected_tree);
        self.expanded = snapshot.expanded;
        self.execution_open = snapshot.execution_open;
        self.proof_open = snapshot.proof_open;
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
    fn description_edit_returns_trimmed_text_for_engine_command() {
        let mut state = SidebarState::default();
        state.begin_description_edit("");
        state.description_input = "  Заготовка древесины  ".to_owned();
        assert_eq!(state.save_description(), "Заготовка древесины");
        state.begin_description_edit("Заготовка древесины");
        state.description_input = "   ".to_owned();
        assert_eq!(state.save_description(), "");
        assert!(!state.editing_description);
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
    fn voice_event_ids_prevent_duplicates_and_survive_snapshot() {
        let mut state = SidebarState::default();
        assert!(state.append_voice_turn("turn-1", "Привет", "Ответ", ""));
        assert!(!state.append_voice_turn("turn-1", "Привет", "Ответ", ""));
        assert!(state.append_voice_turn("turn-2", "Привет", "Ответ", ""));
        let messages = &state.chats[AGENT_ROOT_ID];
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[0].event_id.as_deref(), Some("turn-1:user"));
        assert_eq!(messages[1].event_id.as_deref(), Some("turn-1:agent"));
        let snapshot: SidebarSnapshot =
            serde_json::from_str(&serde_json::to_string(&state.snapshot()).expect("snapshot JSON"))
                .expect("snapshot roundtrip");
        assert_eq!(snapshot.chats[AGENT_ROOT_ID].len(), 4);
        assert_eq!(
            snapshot.chats[AGENT_ROOT_ID][3].event_id.as_deref(),
            Some("turn-2:agent")
        );
    }

    #[test]
    fn collapsed_panels_preview_while_pointer_is_on_sidebar() {
        let mut state = SidebarState::default();
        state.update_hover_previews(Some(egui::pos2(5.0, 100.0)));
        assert!(state.tree_preview);
        assert!(state.process_preview);

        state.update_hover_previews(Some(egui::pos2(state.tree_width - 2.0, 100.0)));
        assert!(state.tree_preview);
        assert!(state.process_preview);
        state.update_hover_previews(Some(egui::pos2(
            state.tree_width + state.process_width - 10.0,
            100.0,
        )));
        assert!(state.tree_preview && state.process_preview);

        state.update_hover_previews(Some(egui::pos2(1200.0, 100.0)));
        assert!(!state.tree_preview && !state.process_preview);
        assert!(!state.pinned);
    }

    #[test]
    fn active_pin_disables_auto_hide_previews() {
        let mut state = SidebarState::default();
        state.pinned = true;
        state.tree_preview = true;
        state.process_preview = true;
        state.update_hover_previews(Some(egui::pos2(1200.0, 100.0)));
        assert!(state.pinned);
        assert!(!state.tree_preview && !state.process_preview);
    }

    #[test]
    fn snapshot_preserves_panel_sizes_and_pinned_state() {
        let mut state = SidebarState::default();
        state.pinned = true;
        state.tree_width = 320.0;
        state.process_width = 480.0;
        let mut restored = SidebarState::default();
        restored.restore(state.snapshot());
        assert!(restored.pinned);
        assert_eq!(restored.tree_width, 320.0);
        assert_eq!(restored.process_width, 480.0);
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

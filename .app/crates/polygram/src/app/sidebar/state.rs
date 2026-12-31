//! Состояние Sidebar и сериализуемый снимок для рабочего пространства.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::app::claude::{ClaudeLink, ClaudeStep};
use crate::app::guide;
use crate::app::meetings::{is_meeting, Draft, Meeting};
use crate::app::poly_memory::MemoryMark;

use super::{
    catalog::Catalog,
    evidence::Evidence,
    model::{SidebarTarget, SidebarTargetKind, AGENT_ROOT_ID, USER_ROOT_ID},
    notes::{NoteMap, Notes},
    sessions::{now_label, ChatSession, SessionInitiator, SessionLink, SessionStatus, NEW_TITLE},
};

mod nodes;
pub use nodes::*;
mod message;
pub use message::*;
mod snapshot;
pub use snapshot::*;
mod talk;

/// Отправитель задания, которое Polygram составил из Запроса.
const REQUEST_SOURCE: &str = "request";

/// Что показано под шапкой узла.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    #[default]
    Chat,
    Notes,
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
    pub chats: BTreeMap<String, Vec<SidebarMessage>>,
    pub sessions: BTreeMap<String, Vec<ChatSession>>,
    pub viewed_sessions: BTreeMap<String, String>,
    /// Вместо сообщений показан список сессий текущего чата.
    pub session_list_open: bool,
    pub session_query: String,
    pub node_configs: BTreeMap<String, NodeAgentConfig>,
    /// Файлы из описаний, см. `description.rs`.
    pub given_files: BTreeSet<String>,
    pub poly_description: String,
    pub claude_own_key: bool,
    pub poly_executes: bool,
    pub internet_backups: bool,
    pub poly_memory: MemoryMark,
    /// Результаты, отмеченные исполнителем до конца ответа.
    pub pending_results: Vec<super::result_report::PendingResult>,
    pub notes: Notes,
    /// Видимые номера показателей по их внутреннему имени.
    pub metric_ids: BTreeMap<String, String>,
    /// Отделы, процессы и показатели, которые можно отметить знаком «@».
    pub catalog: std::sync::Arc<Catalog>,
    /// Карту или номера заменили целиком.
    pub catalog_stale: bool,
    pub note_history: Option<super::note_history::History>,
    /// Чаты с непрочитанным ответом: белая точка в древе.
    pub unread: BTreeSet<String>,
    /// Нажатая в чате ссылка.
    pub follow: Option<super::markdown::Link>,
    /// Чат занимает всё место карты.
    pub full: bool,
    pub tree_hidden: bool,
    pub meetings: BTreeMap<String, Meeting>,
    /// Состав Совещания, который отмечают в древе.
    pub meeting_draft: Option<Draft>,
    /// Совещание, об удалении которого сейчас спрашивают.
    pub confirm_meeting_delete: Option<String>,
    /// Другой человек, чей ответ сейчас вписывают в Совещание.
    pub reply_for: Option<String>,
    pub dropped_node: Option<Dragged>,
    /// Слова диктовки, которые сейчас стоят в конце поля.
    pub dictating: Option<(String, String)>,
    pub tab: Tab,
    /// Запомненная вкладка («Чат» / «Заметки») для каждого узла.
    pub node_tabs: BTreeMap<String, Tab>,
    /// Введённое имя пользователя; пустое показывается как «Я».
    pub user_name: String,
    pub editing_description: bool,
    pub description_input: String,
    pub composer: String,
    /// Локальные файлы, выбранные для следующего сообщения.
    pub pending_attachments: Vec<ChatWidget>,
    pub attach: Option<super::attach::Attach>,
    /// Если задано, composer отправляет сообщение от текущего узла разрешённому получателю.
    pub outgoing_target: Option<String>,
    /// Выделенная строка списка получателей под «@».
    pub mention_index: usize,
    /// Позиция «@», список для которого закрыли без выбора.
    pub mention_closed: Option<usize>,
    /// Сообщение, для которого открыт выбор разрешённого получателя.
    pub forward_message: Option<(String, usize)>,
    /// Курсор встанет в поле сообщения: человек пишет замечание к возвращённой работе.
    pub focus_composer: bool,
    /// Сообщение Процесса, которое отмечают как результат.
    pub result_report: Option<super::result_report::ResultReport>,
    pub branch_draft: Option<super::branch::BranchDraft>,
    /// Временный ввод нового секрета; никогда не входит в снимок.
    pub secret_inputs: BTreeMap<String, String>,
    pub image_cache: super::chat_image::ImageCache,
    pub settings_target: Option<String>,
    /// Готовые вопросы Поли и отметка, что их уже задавали.
    pub guide_questions: Vec<(String, bool)>,
    /// Карточки настроек, которые потом поменяли в другом месте.
    pub stale_changes: BTreeSet<String>,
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
            chats: BTreeMap::new(),
            sessions: BTreeMap::new(),
            viewed_sessions: BTreeMap::new(),
            session_list_open: false,
            session_query: String::new(),
            node_configs: BTreeMap::new(),
            given_files: BTreeSet::new(),
            poly_description: String::new(),
            claude_own_key: false,
            poly_executes: false,
            internet_backups: false,
            poly_memory: MemoryMark::default(),
            pending_results: Vec::new(),
            notes: Notes::default(),
            metric_ids: BTreeMap::new(),
            catalog: std::sync::Arc::default(),
            catalog_stale: false,
            note_history: None,
            unread: BTreeSet::new(),
            follow: None,
            full: false,
            tree_hidden: false,
            meetings: BTreeMap::new(),
            meeting_draft: None,
            confirm_meeting_delete: None,
            reply_for: None,
            dropped_node: None,
            dictating: None,
            tab: Tab::default(),
            node_tabs: BTreeMap::new(),
            user_name: String::new(),
            editing_description: false,
            description_input: String::new(),
            composer: String::new(),
            pending_attachments: Vec::new(),
            attach: None,
            outgoing_target: None,
            mention_index: 0,
            mention_closed: None,
            forward_message: None,
            focus_composer: false,
            result_report: None,
            branch_draft: None,
            secret_inputs: BTreeMap::new(),
            image_cache: super::chat_image::ImageCache::default(),
            settings_target: None,
            guide_questions: Vec::new(),
            stale_changes: BTreeSet::new(),
            evidence: BTreeMap::new(),
            pending_replies: VecDeque::new(),
        }
    }
}

impl SidebarState {
    pub fn tab_for(&self, target_id: &str) -> Tab {
        self.node_tabs.get(target_id).copied().unwrap_or_else(|| {
            if target_id == USER_ROOT_ID {
                Tab::Notes
            } else {
                Tab::Chat
            }
        })
    }

    pub fn set_tab(&mut self, target_id: &str, tab: Tab) {
        self.tab = tab;
        if !super::model::is_screen_id(target_id) {
            self.node_tabs.insert(target_id.to_owned(), tab);
        }
    }

    pub fn select_target(&mut self, target_id: String) {
        if self.selected_tree.as_deref() == Some(target_id.as_str()) {
            return;
        }
        if !super::model::is_screen_id(&target_id) {
            self.tab = self.tab_for(&target_id);
        }
        self.selected_tree = Some(target_id);
        self.editing_description = false;
        self.description_input.clear();
        self.composer.clear();
        self.pending_attachments.clear();
        self.outgoing_target = None;
        self.reply_for = None;
        self.dropped_node = None;
        self.mention_index = 0;
        self.mention_closed = None;
        self.forward_message = None;
        self.session_list_open = false;
        self.session_query.clear();
    }

    pub fn select_poly(&mut self) {
        self.select_target(AGENT_ROOT_ID.to_owned());
    }

    pub fn select_user(&mut self) {
        self.select_target(USER_ROOT_ID.to_owned());
    }

    pub fn open_settings(&mut self, target_id: String) {
        self.settings_target = Some(target_id);
    }

    pub fn close_settings(&mut self) {
        self.settings_target = None;
    }

    /// При неактивном Pin показывает панели только при наведении на левый край или сам Sidebar.
    pub fn update_hover_previews(&mut self, pointer: Option<egui::Pos2>) {
        if self.pinned || self.full {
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
        let tree_right = if tree_present && !self.tree_hidden {
            self.tree_width
        } else {
            0.0
        };
        if !self.tree_preview && (0.0..=12.0).contains(&pointer.x) {
            self.tree_preview = true;
            self.process_preview = true;
        }
        if !self.process_preview && tree_present && (pointer.x - tree_right).abs() <= 10.0 {
            self.process_preview = true;
        }

        let expanded_right = (if self.tree_preview && !self.tree_hidden {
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

    /// Панель узла на экране: закреплена, вызвана указателем или занимает весь экран.
    pub fn is_shown(&self) -> bool {
        self.pinned || self.process_preview || self.full
    }

    /// Экран «Заметки» или развёрнутый чат занимает место карты.
    pub fn covers_map(&self) -> bool {
        self.full
            || self.meeting_draft.is_none()
                && self
                    .selected_tree
                    .as_deref()
                    .is_some_and(super::model::is_screen_id)
    }

    pub fn shows(&self, screen: &str) -> bool {
        self.meeting_draft.is_none() && self.selected_tree.as_deref() == Some(screen)
    }

    /// Открыто окно, в котором мог остаться недописанный текст.
    pub fn editing_in_window(&self) -> bool {
        self.result_report.is_some() || self.branch_draft.is_some() || self.meeting_draft.is_some()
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
    fn user_name_is_saved_and_old_files_open_with_the_tree_visible() {
        let mut state = SidebarState::default();
        state.restore(
            serde_json::from_str(r#"{"expanded":["agent-poly","1"]}"#).expect("old snapshot"),
        );
        assert!(state.expanded.contains(USER_ROOT_ID));
        assert!(state.user_name.is_empty());

        state.user_name = "Андрей ".to_owned();
        state.expanded.remove(USER_ROOT_ID);
        let json = serde_json::to_string(&state.snapshot()).expect("snapshot JSON");
        let mut restored = SidebarState::default();
        restored.restore(serde_json::from_str(&json).expect("snapshot"));
        assert_eq!(restored.user_name, "Андрей");
        assert!(!restored.expanded.contains(USER_ROOT_ID));
    }

    #[test]
    fn a_map_with_former_tasks_opens_without_them() {
        let old = r#"{"selected_tree":"today","todos":{"user-me":[{"id":"todo_1","title":"Старое","done":false}]},
            "chats":{"agent-poly":[{"role":"agent","text":"Зафиксировала.","time":"28.12.2026 10:00","widgets":[{"type":"actions","actions":[
            {"id":"open-todo","label":"To-Do","kind":{"open_todo":{"target_id":"user-me"}}},
            {"id":"open-note","label":"Открыть","kind":{"open_note":{"note_id":"n1"}}}]}]}]}}"#;
        let snapshot: SidebarSnapshot = serde_json::from_str(old).unwrap();
        let ChatWidget::Actions { actions } = &snapshot.chats["agent-poly"][0].widgets[0] else {
            panic!("кнопки")
        };
        assert_eq!(
            actions
                .iter()
                .map(|action| action.id.as_str())
                .collect::<Vec<_>>(),
            ["open-note"]
        );
        assert!(!serde_json::to_string(&snapshot).unwrap().contains("Старое"));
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

    #[test]
    fn node_entity_origin_and_hops_survive_snapshot() {
        let mut state = SidebarState::default();
        state.set_node_config(
            "205",
            NodeAgentConfig {
                entity: NodeEntityKind::Human,
                model: "litellm:local/model".to_owned(),
                ..Default::default()
            },
        );
        assert!(state.append_routed_message_once(
            "205",
            "1",
            "Отдел",
            "Задача".to_owned(),
            "route-1".to_owned(),
            vec![ChatWidget::File {
                title: "Доказательство".to_owned(),
                path: "artifact.png".to_owned(),
                open_label: "Открыть".to_owned(),
            }],
            2,
        ));
        assert!(state.awaiting_human_reply("205"));
        let waiting = state.awaiting_session("205").expect("ждущая сессия");
        assert!(state.complete_session(
            "205",
            &waiting,
            "Ручной ответ".to_owned(),
            "human-1".to_owned(),
            Vec::new(),
            SessionStatus::Done,
        ));
        assert!(!state.awaiting_human_reply("205"));

        let snapshot: SidebarSnapshot =
            serde_json::from_str(&serde_json::to_string(&state.snapshot()).expect("snapshot JSON"))
                .expect("snapshot roundtrip");
        assert_eq!(snapshot.node_configs["205"].entity, NodeEntityKind::Human);
        assert_eq!(snapshot.node_configs["205"].model, "litellm:local/model");
        assert_eq!(snapshot.chats["205"][0].source_id.as_deref(), Some("1"));
        assert_eq!(snapshot.chats["205"][0].hop, 2);
        assert!(matches!(
            snapshot.chats["205"][0].widgets[0],
            ChatWidget::File { .. }
        ));
    }

    #[test]
    fn attachment_only_message_is_persisted_and_deduplicated() {
        let mut state = SidebarState::default();
        let widget = ChatWidget::File {
            title: "Доказательство".to_owned(),
            path: "proof.pdf".to_owned(),
            open_label: "Открыть".to_owned(),
        };
        assert!(state.append_widget_message_once(
            "205",
            MessageRole::User,
            String::new(),
            "attachment-only".to_owned(),
            vec![widget],
        ));
        assert!(!state.append_widget_message_once(
            "205",
            MessageRole::User,
            String::new(),
            "attachment-only".to_owned(),
            vec![ChatWidget::Status {
                text: "Дубликат".to_owned(),
            }],
        ));
        assert!(!state.append_widget_message_once(
            "205",
            MessageRole::User,
            String::new(),
            "empty".to_owned(),
            Vec::new(),
        ));
        assert_eq!(state.chats["205"].len(), 1);
        assert_eq!(state.chats["205"][0].widgets.len(), 1);
        assert!(state.chats["205"][0].text.is_empty());
    }

    #[test]
    fn entity_tabs_persist_and_legacy_poly_memory_moves_to_poly() {
        let mut state = SidebarState::default();
        state.set_tab(USER_ROOT_ID, Tab::Chat);
        state.set_tab(AGENT_ROOT_ID, Tab::Notes);
        state.set_tab("370", Tab::Notes);
        state.select_target("370".to_owned());
        state.notes.set(
            "note_about_me".to_owned(),
            Some(std::sync::Arc::new(super::super::notes::Note {
                owner: USER_ROOT_ID.to_owned(),
                title: "Обо мне".to_owned(),
                text: "- Кратко".to_owned(),
                ..Default::default()
            })),
        );
        let json = serde_json::to_string(&state.snapshot()).unwrap();
        let mut restored = SidebarState::default();
        restored.restore(serde_json::from_str(&json).unwrap());
        assert_eq!(restored.tab_for(USER_ROOT_ID), Tab::Chat);
        assert_eq!(restored.tab_for(AGENT_ROOT_ID), Tab::Notes);
        assert_eq!(restored.tab_for("370"), Tab::Notes);
        assert_eq!(restored.tab, Tab::Notes);
        assert_eq!(
            restored.notes.get("note_about_me").unwrap().owner,
            AGENT_ROOT_ID
        );
    }
}

//! Что из боковой панели сохраняется в карте.

use super::*;

pub(super) fn default_true() -> bool {
    true
}

pub(super) fn default_expanded() -> BTreeSet<String> {
    BTreeSet::from([USER_ROOT_ID.to_owned(), AGENT_ROOT_ID.to_owned()])
}

pub(super) fn default_selected_tree() -> Option<String> {
    Some(AGENT_ROOT_ID.to_owned())
}

pub(super) fn default_tree_width() -> f32 {
    320.0
}

pub(super) fn default_process_width() -> f32 {
    440.0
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
    /// Блоков «Выполнение» и «Доказательство» больше нет; поля оставлены для downgrade.
    #[serde(default = "default_true")]
    pub execution_open: bool,
    #[serde(default = "default_true")]
    pub proof_open: bool,
    /// Legacy-копия только для миграции в Engine; новые снимки её не содержат.
    #[serde(default, skip_serializing)]
    pub descriptions: BTreeMap<String, String>,
    pub chats: BTreeMap<String, Vec<SidebarMessage>>,
    /// Сессии каждого чата в порядке начала.
    pub sessions: BTreeMap<String, Vec<ChatSession>>,
    /// Открытые прошлые сессии; без записи чат показывает самую новую.
    pub viewed_sessions: BTreeMap<String, String>,
    /// Сущность и собственная модель каждого Отдела/Процесса.
    pub node_configs: BTreeMap<String, NodeAgentConfig>,
    /// Файлы и папки, которые человек назвал в описаниях: агентам можно их читать.
    #[serde(default)]
    pub given_files: BTreeSet<String>,
    /// Описание Поли — её дополнительный контекст; у Отделов и Процессов оно хранится в Engine.
    pub poly_description: String,
    /// Claude Code работает со своим ключом API; по умолчанию — с подпиской.
    #[serde(default)]
    pub claude_own_key: bool,
    /// Человек выбрал исполнителем модель Поли, Claude Code ему не нужен.
    #[serde(default)]
    pub poly_executes: bool,
    /// Копии карты хранятся в интернете. Включает только человек.
    #[serde(default)]
    pub internet_backups: bool,
    /// Имя пользователя на вершине иерархии. `None` — файл версии, где «Я» ещё не было.
    pub user_name: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub notes: NoteMap,
    /// Папка с файлами заметок и файл каждой заметки в ней: их тексты в карту не записываются.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note_root: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub note_files: BTreeMap<String, String>,
    #[serde(default)]
    pub notes_by_day: bool,
    pub metric_ids: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub unread: BTreeSet<String>,
    /// Чат развёрнут на весь экран, древо скрыто.
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub tree_hidden: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub meetings: BTreeMap<String, Meeting>,
    /// До какого места разговоры с Поли записаны в её память.
    #[serde(default, skip_serializing_if = "MemoryMark::is_empty")]
    pub poly_memory: MemoryMark,
    /// Активная вкладка панели («Чат» / «Заметки») и выбор по каждому узлу.
    #[serde(default)]
    pub tab: Tab,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub node_tabs: BTreeMap<String, Tab>,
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
            sessions: BTreeMap::new(),
            viewed_sessions: BTreeMap::new(),
            node_configs: BTreeMap::new(),
            given_files: BTreeSet::new(),
            poly_description: String::new(),
            claude_own_key: false,
            poly_executes: false,
            internet_backups: false,
            user_name: None,
            poly_memory: Default::default(),
            notes: NoteMap::new(),
            note_root: String::new(),
            note_files: BTreeMap::new(),
            notes_by_day: false,
            metric_ids: BTreeMap::new(),
            unread: BTreeSet::new(),
            full: false,
            tree_hidden: false,
            meetings: BTreeMap::new(),
            tab: Tab::default(),
            node_tabs: BTreeMap::new(),
        }
    }
}

impl SidebarState {
    pub fn snapshot(&self) -> SidebarSnapshot {
        SidebarSnapshot {
            tree_visible: true,
            process_visible: true,
            pinned: self.pinned,
            tree_width: self.tree_width,
            process_width: self.process_width,
            selected_tree: self.selected_tree.clone(),
            selected_process: self.selected_tree.clone().filter(|id| {
                !super::super::model::is_root_id(id)
                    && !is_meeting(id)
                    && !super::super::model::is_screen_id(id)
            }),
            expanded: self.expanded.clone(),
            execution_open: true,
            proof_open: true,
            descriptions: BTreeMap::new(),
            chats: self.chats.clone(),
            sessions: self.sessions.clone(),
            viewed_sessions: self.viewed_sessions.clone(),
            node_configs: self.node_configs.clone(),
            given_files: self.given_files.clone(),
            poly_description: self.poly_description.clone(),
            claude_own_key: self.claude_own_key,
            poly_executes: self.poly_executes,
            internet_backups: self.internet_backups,
            user_name: Some(self.user_name.trim().to_owned()),
            poly_memory: self.poly_memory.clone(),
            notes: self.notes.items().clone(),
            note_root: self.notes.disk.root().to_string_lossy().into_owned(),
            note_files: self.notes.disk.paths().clone(),
            notes_by_day: self.notes.by_day,
            metric_ids: self.metric_ids.clone(),
            unread: self.unread.clone(),
            full: self.full,
            tree_hidden: self.tree_hidden,
            meetings: self.meetings.clone(),
            tab: self.tab,
            node_tabs: self.node_tabs.clone(),
        }
    }

    /// Возвращает `true`, если прежняя переписка только что разложена по сессиям.
    pub fn restore(&mut self, snapshot: SidebarSnapshot) -> bool {
        self.pinned = snapshot.pinned;
        // 280 и 400 — прежняя ширина по умолчанию: в ней названия обрывались.
        self.tree_width = if snapshot.tree_width == 280.0 {
            default_tree_width()
        } else {
            snapshot.tree_width.clamp(160.0, 640.0)
        };
        self.process_width = if snapshot.process_width == 400.0 {
            default_process_width()
        } else {
            snapshot.process_width.clamp(320.0, 720.0)
        };
        self.tree_preview = false;
        self.process_preview = false;
        self.selected_tree = snapshot
            .selected_tree
            .or(snapshot.selected_process)
            .or_else(default_selected_tree);
        self.expanded = snapshot.expanded;
        // В прежних файлах «Я» не было: без этого всё древо открылось бы свёрнутым.
        if snapshot.user_name.is_none() {
            self.expanded.insert(USER_ROOT_ID.to_owned());
        }
        self.user_name = snapshot.user_name.unwrap_or_default();
        self.chats = snapshot.chats;
        self.sessions = snapshot.sessions;
        self.viewed_sessions = snapshot.viewed_sessions;
        self.session_list_open = false;
        self.session_query.clear();
        self.node_configs = snapshot.node_configs;
        self.claude_own_key = snapshot.claude_own_key;
        self.poly_executes = snapshot.poly_executes;
        self.internet_backups = snapshot.internet_backups;
        self.poly_memory = snapshot.poly_memory;
        self.notes.replace(snapshot.notes);
        // Заметки памяти Поли из прежних версий принадлежали пользователю: переносим их к самой Поли.
        for id in ["note_about_me", "note_begun"] {
            if self
                .notes
                .get(id)
                .is_some_and(|note| note.owner == USER_ROOT_ID)
            {
                self.notes.set_owner(id, AGENT_ROOT_ID);
            }
        }
        self.notes.by_day = snapshot.notes_by_day;
        self.tab = snapshot.tab;
        self.node_tabs = snapshot.node_tabs;
        if let Some(selected) = self
            .selected_tree
            .clone()
            .filter(|id| !super::super::model::is_screen_id(id))
        {
            if let Some(saved_tab) = self.node_tabs.get(&selected).copied() {
                self.tab = saved_tab;
            }
        }
        self.metric_ids = snapshot.metric_ids;
        self.catalog = std::sync::Arc::default();
        self.unread = snapshot.unread;
        self.full = snapshot.full;
        self.tree_hidden = snapshot.tree_hidden;
        self.meetings = snapshot.meetings;
        self.meeting_draft = None;
        self.reply_for = None;
        self.dropped_node = None;
        self.result_report = None;
        self.branch_draft = None;
        self.given_files = snapshot.given_files;
        self.poly_description = snapshot.poly_description;
        self.query.clear();
        self.editing_description = false;
        self.description_input.clear();
        self.composer.clear();
        self.pending_attachments.clear();
        self.outgoing_target = None;
        self.mention_index = 0;
        self.mention_closed = None;
        self.forward_message = None;
        self.settings_target = None;
        self.evidence.clear();
        self.pending_replies.clear();
        let migrated = self.migrate_legacy_messages();
        self.number_sessions();
        migrated
    }
}

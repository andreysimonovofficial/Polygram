//! Состояние Sidebar и сериализуемый снимок для рабочего пространства.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::app::claude::{ClaudeLink, ClaudeStep};
use crate::app::guide;
use crate::app::meetings::{is_meeting, Draft, Meeting};

use super::{
    catalog::Catalog,
    evidence::Evidence,
    model::{SidebarTarget, SidebarTargetKind, AGENT_ROOT_ID, USER_ROOT_ID},
    sessions::{now_label, ChatSession, SessionInitiator, SessionLink, SessionStatus, NEW_TITLE},
    notes::{NoteMap, Notes},
    todo::TodoItem,
};

fn default_true() -> bool {
    true
}

fn default_expanded() -> BTreeSet<String> {
    BTreeSet::from([USER_ROOT_ID.to_owned(), AGENT_ROOT_ID.to_owned()])
}

fn default_selected_tree() -> Option<String> {
    Some(AGENT_ROOT_ID.to_owned())
}

fn default_tree_width() -> f32 {
    320.0
}

fn default_process_width() -> f32 {
    440.0
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeEntityKind {
    /// Сам пользователь с вершины древа. Новые узлы получают эту роль.
    Me,
    /// Значение для узлов без записи: так прежние карты сохраняют исполнителей.
    #[default]
    Agent,
    Human,
    /// Родительский Отдел сам выполняет этот Процесс.
    Department,
}

impl NodeEntityKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Me => "Я",
            Self::Agent => "Агент",
            Self::Human => "Другой человек",
            Self::Department => "Отдел",
        }
    }

    pub fn from_code(code: &str) -> Result<Self, String> {
        match code {
            "me" => Ok(Self::Me),
            "agent" => Ok(Self::Agent),
            "human" => Ok(Self::Human),
            "department" => Ok(Self::Department),
            other => Err(format!("Неизвестный исполнитель: {other}")),
        }
    }

    /// Люди отвечают сами: сообщение им не запускает модель.
    pub fn is_person(self) -> bool {
        matches!(self, Self::Me | Self::Human)
    }

    /// Кнопка ручного ответа; у агента её нет.
    pub fn reply_label(self) -> Option<&'static str> {
        match self {
            Self::Me => Some("Ответить"),
            Self::Agent | Self::Department => None,
            Self::Human => Some("Ответ человека"),
        }
    }
}

/// Настройки конкретного узла; пустая модель означает наследование.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct NodeAgentConfig {
    pub entity: NodeEntityKind,
    pub model: String,
    /// Голосовые звонки выключены; по умолчанию узел их принимает.
    pub calls_off: bool,
    /// Голос узла в звонках; пусто — ещё не звучал.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub voice: String,
    /// Связь чата с Claude Code на этом компьютере.
    #[serde(skip_serializing_if = "ClaudeLink::is_empty")]
    pub claude: ClaudeLink,
    /// Образец для следующих работ этого узла.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample: Option<WorkSample>,
}

/// Отправитель задания, которое Polygram составил из Запроса.
const REQUEST_SOURCE: &str = "request";

/// Ответ, отмеченный результатом: новая работа получает его вместе с поправками человека.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkSample {
    pub event_id: String,
    /// Чем выше, тем важнее отметка: исполнитель, руководитель, человек.
    pub rank: u8,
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
    StartEnterprise {
        enterprise_id: String,
    },
    TourEnterprise {
        enterprise_id: String,
    },
    ChooseFolder {
        enterprise_id: String,
    },
    RetryProcess {
        process_id: String,
    },
    TogglePause {
        target_id: String,
    },
    OpenPath {
        path: String,
    },
    SaveSecret {
        target_id: String,
        provider: String,
    },
    ForwardMessage {
        source_id: String,
        message_index: usize,
    },
    StopClaude {
        target_id: String,
    },
    ConnectClaude,
    /// Готовый ответ в помощи Поли.
    Guide(guide::Ask),
    /// «Да» или «Не надо» в карточке настройки.
    AnswerChange {
        id: String,
        yes: bool,
    },
    UndoChange {
        id: String,
    },
    /// Ответ на вопрос агента перед важным шагом.
    AnswerStep {
        target_id: String,
        session_id: String,
        step: String,
        allow: bool,
        #[serde(default)]
        grant: Grant,
    },
    AutopilotOff {
        target_id: String,
    },
    /// Не ждать сервер: выполнить задачу на этом компьютере.
    RunClaudeHere {
        target_id: String,
    },
    OpenTodo {
        target_id: String,
    },
    OpenNote {
        note_id: String,
    },
    /// Ответить агенту одной кнопкой.
    Reply {
        target_id: String,
        text: String,
    },
    RepeatInBranch {
        target_id: String,
        event_id: String,
    },
    MarkResult {
        process_id: String,
        message_index: usize,
    },
    AcceptResult {
        process_id: String,
        message_index: usize,
    },
    ReturnResult {
        process_id: String,
        message_index: usize,
    },
    /// Доказательство в карточке: ссылка, а без неё файл, который выберет человек.
    AttachProof {
        process_id: String,
        message_index: usize,
        link: Option<String>,
    },
}

/// Отдел или Процесс, который тянут из древа в разговор Совещания.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dragged {
    pub id: String,
    pub name: String,
}

/// На что распространяется «Разрешить».
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Grant {
    #[default]
    Once,
    Similar,
    All,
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
    /// Заметка или цитата из неё. Текст виден агенту сразу, целиком он читает её по `id`.
    Note {
        id: String,
        title: String,
        text: String,
        quote: bool,
    },
    Secret {
        title: String,
        provider: String,
        configured: bool,
    },
    Actions {
        actions: Vec<ChatAction>,
    },
    /// Настройка, которую поменяла Поли или просит поменять.
    Change(Box<guide::Change>),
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
    /// Узел-отправитель для межузлового сообщения; у обычного ввода пользователя его нет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    /// Число межузловых передач ограничивает автоматические цепочки.
    #[serde(default)]
    pub hop: u8,
    /// Сессия чата, которой принадлежит сообщение; пусто только в старых файлах.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Шаг Claude Code, от которого можно начать новую ветку.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude: Option<ClaudeStep>,
    /// Сообщение отмечено результатом и показано карточкой.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Box<super::result_card::ResultCard>>,
}

impl SidebarMessage {
    pub(super) fn new(role: MessageRole, text: String, session_id: &str) -> Self {
        Self {
            role,
            text: text.trim().to_owned(),
            time: now_label(),
            event_id: None,
            widgets: Vec::new(),
            source_id: None,
            source_name: None,
            hop: 0,
            session_id: Some(session_id.to_owned()),
            claude: None,
            result: None,
        }
    }
}

#[derive(Clone, Debug)]
struct PendingReply {
    target_id: String,
    target_name: String,
    session_id: String,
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
    /// Описание Поли — её дополнительный контекст; у Отделов и Процессов оно хранится в Engine.
    pub poly_description: String,
    /// To-Do пользователя, Отделов и Процессов.
    pub todos: BTreeMap<String, Vec<TodoItem>>,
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
            poly_description: String::new(),
            todos: BTreeMap::new(),
            claude_own_key: false,
            poly_executes: false,
            internet_backups: false,
            user_name: None,
            notes: NoteMap::new(),
            note_root: String::new(),
            note_files: BTreeMap::new(),
            metric_ids: BTreeMap::new(),
            unread: BTreeSet::new(),
            full: false,
            tree_hidden: false,
            meetings: BTreeMap::new(),
        }
    }
}

/// Что показано под шапкой узла.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tab {
    #[default]
    Chat,
    Tasks,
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
    pub poly_description: String,
    pub todos: BTreeMap<String, Vec<TodoItem>>,
    pub claude_own_key: bool,
    pub poly_executes: bool,
    pub internet_backups: bool,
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
    /// Новая задача на экране «Задачи» и кому она.
    pub task_input: String,
    pub task_owner: Option<String>,
    pub task_owner_query: String,
    pub frozen_open: bool,
    /// Планы Поли, на которые человек ответил «Не сейчас».
    pub declined_plans: BTreeSet<String>,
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
    /// Другой человек, чей ответ сейчас вписывают в Совещание.
    pub reply_for: Option<String>,
    pub dropped_node: Option<Dragged>,
    /// Слова диктовки, которые сейчас стоят в конце поля.
    pub dictating: Option<(String, String)>,
    pub tab: Tab,
    /// Названия узлов для общего списка задач; обновляются, пока он открыт.
    pub node_names: BTreeMap<String, String>,
    /// Чья новая задача сейчас набрана в поле.
    pub todo_owner: String,
    pub todo_done_open: bool,
    pub todo_input: String,
    pub todo_query: String,
    /// Куда записана последняя задача: на этот список ведёт кнопка в ответе Поли.
    pub last_todo_owner: String,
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
    /// Сколько дел ждут человека на экране «Сегодня».
    pub today_waiting: usize,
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
            poly_description: String::new(),
            todos: BTreeMap::new(),
            claude_own_key: false,
            poly_executes: false,
            internet_backups: false,
            pending_results: Vec::new(),
            notes: Notes::default(),
            metric_ids: BTreeMap::new(),
            catalog: std::sync::Arc::default(),
            catalog_stale: false,
            note_history: None,
            task_input: String::new(),
            task_owner: None,
            task_owner_query: String::new(),
            frozen_open: false,
            declined_plans: BTreeSet::new(),
            unread: BTreeSet::new(),
            follow: None,
            full: false,
            tree_hidden: false,
            meetings: BTreeMap::new(),
            meeting_draft: None,
            reply_for: None,
            dropped_node: None,
            dictating: None,
            tab: Tab::default(),
            node_names: BTreeMap::new(),
            todo_owner: USER_ROOT_ID.to_owned(),
            todo_done_open: false,
            todo_input: String::new(),
            todo_query: String::new(),
            last_todo_owner: USER_ROOT_ID.to_owned(),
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
            today_waiting: 0,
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
    pub fn select_target(&mut self, target_id: String) {
        if self.selected_tree.as_deref() == Some(target_id.as_str()) {
            return;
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

    pub fn mark_secret_configured(&mut self, target_id: &str, provider: &str) {
        if let Some(messages) = self.chats.get_mut(target_id) {
            for widget in messages.iter_mut().flat_map(|message| &mut message.widgets) {
                if let ChatWidget::Secret {
                    provider: widget_provider,
                    configured,
                    ..
                } = widget
                {
                    if widget_provider == provider {
                        *configured = true;
                    }
                }
            }
        }
    }

    pub fn open_settings(&mut self, target_id: String) {
        self.settings_target = Some(target_id);
    }

    pub fn close_settings(&mut self) {
        self.settings_target = None;
    }

    pub fn node_config(&self, target_id: &str) -> NodeAgentConfig {
        self.node_configs
            .get(target_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn node_entity(&self, target_id: &str) -> NodeEntityKind {
        self.node_config(target_id).entity
    }

    /// Исполнитель открытого чата; Поли — всегда агент.
    pub fn chat_entity(&self, target: &SidebarTarget) -> NodeEntityKind {
        if target.kind == SidebarTargetKind::Poly {
            NodeEntityKind::Agent
        } else {
            self.node_entity(&target.id)
        }
    }

    /// Карты до 0.1.14 хранили шаг Claude Code, а не отмеченное сообщение.
    fn migrate_samples(&mut self) {
        for (target_id, config) in &mut self.node_configs {
            let Some(step) = config.claude.success.take() else { continue };
            let marked = self.chats.get(target_id).and_then(|messages| {
                let same = |message: &&SidebarMessage| {
                    message.claude.as_ref().is_some_and(|known| known.session == step.session && known.message == step.message)
                };
                messages.iter().rfind(same)?.event_id.clone()
            });
            if config.sample.is_none() {
                config.sample = marked.map(|event_id| WorkSample { event_id, rank: 1 });
            }
        }
    }

    pub fn set_node_config(&mut self, target_id: &str, config: NodeAgentConfig) {
        self.node_configs.insert(target_id.to_owned(), config);
    }

    /// Новый узел исполняет пользователь, если команда не назначила другого.
    pub fn assign_new_node(&mut self, target_id: &str) {
        self.node_configs
            .entry(target_id.to_owned())
            .or_insert_with(|| NodeAgentConfig {
                entity: NodeEntityKind::Me,
                ..NodeAgentConfig::default()
            });
    }

    pub fn awaiting_human_reply(&self, target_id: &str) -> bool {
        self.awaiting_session(target_id).is_some()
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
        self.append_widget_message_once(target_id, role, text, event_id, Vec::new())
    }

    /// Добавляет сохраняемое сообщение с универсальными виджетами ровно один раз.
    /// Сообщение пользователя открывает новую сессию сотрудника или продолжает сессию Поли,
    /// сообщение агента — уведомление.
    pub fn append_widget_message_once(
        &mut self,
        target_id: &str,
        role: MessageRole,
        text: String,
        event_id: String,
        widgets: Vec<ChatWidget>,
    ) -> bool {
        if self.is_empty_or_known(target_id, &text, &event_id, &widgets) {
            return false;
        }
        let session_id = match role {
            MessageRole::User => {
                self.begin_session(target_id, SessionInitiator::User, &text, &widgets)
            }
            MessageRole::Agent => self.notice_session(target_id, &text),
        };
        let mut message = SidebarMessage::new(role, text, &session_id);
        message.event_id = Some(event_id);
        message.widgets = widgets;
        self.push_message(target_id, message);
        true
    }

    /// Пустое сообщение или уже записанное событие не добавляется.
    pub(super) fn is_empty_or_known(
        &self,
        target_id: &str,
        text: &str,
        event_id: &str,
        widgets: &[ChatWidget],
    ) -> bool {
        (text.trim().is_empty() && widgets.is_empty())
            || self.chats.get(target_id).is_some_and(|messages| {
                messages
                    .iter()
                    .any(|message| message.event_id.as_deref() == Some(event_id))
            })
    }

    pub(super) fn push_message(&mut self, target_id: &str, message: SidebarMessage) {
        self.chats
            .entry(target_id.to_owned())
            .or_default()
            .push(message);
    }

    /// Добавляет входящее сообщение другого узла вместе с разрешёнными вложениями.
    pub fn append_routed_message_once(
        &mut self,
        target_id: &str,
        source_id: &str,
        source_name: &str,
        text: String,
        event_id: String,
        widgets: Vec<ChatWidget>,
        hop: u8,
    ) -> bool {
        if self.is_empty_or_known(target_id, &text, &event_id, &widgets) {
            return false;
        }
        let initiator = SessionInitiator::Node {
            name: source_name.to_owned(),
        };
        let session_id = self.begin_session(target_id, initiator, &text, &widgets);
        let mut message = SidebarMessage::new(MessageRole::User, text, &session_id);
        message.event_id = Some(event_id);
        message.widgets = widgets;
        message.source_id = Some(source_id.to_owned());
        message.source_name = Some(source_name.to_owned());
        message.hop = hop;
        self.push_message(target_id, message);
        true
    }

    /// Процесс начинает работу: задание составил сам Polygram, поэтому отправителя-узла нет.
    pub fn append_start(
        &mut self,
        target_id: &str,
        text: String,
        event_id: String,
        widgets: Vec<ChatWidget>,
        source: Option<SessionLink>,
    ) {
        let session_id = self.begin_session(target_id, SessionInitiator::Production, "Старт по Запросу", &[]);
        if let Some(source) = source {
            self.link_session(target_id, &session_id, source);
        }
        let mut message = SidebarMessage::new(MessageRole::User, text, &session_id);
        message.event_id = Some(event_id);
        message.widgets = widgets;
        message.source_id = Some(REQUEST_SOURCE.to_owned());
        self.push_message(target_id, message);
    }

    /// Превращает финальный голосовой turn в обычные сообщения user/agent.
    pub fn append_voice_turn(
        &mut self,
        event_id: &str,
        heard: &str,
        response: &str,
        error: &str,
    ) -> bool {
        self.append_voice_turn_with_widgets(event_id, heard, response, error, Vec::new())
    }

    pub fn append_voice_turn_with_widgets(
        &mut self,
        event_id: &str,
        heard: &str,
        response: &str,
        error: &str,
        agent_widgets: Vec<ChatWidget>,
    ) -> bool {
        let user_event = format!("{event_id}:user");
        let mut changed = false;
        if !self.is_empty_or_known(AGENT_ROOT_ID, heard, &user_event, &[]) {
            let session_id = self.begin_session(AGENT_ROOT_ID, SessionInitiator::Voice, heard, &[]);
            let mut message = SidebarMessage::new(MessageRole::User, heard.to_owned(), &session_id);
            message.event_id = Some(user_event.clone());
            self.push_message(AGENT_ROOT_ID, message);
            changed = true;
        }
        let (agent_text, status) = if error.trim().is_empty() {
            (response.to_owned(), SessionStatus::Done)
        } else {
            (
                format!("Не удалось выполнить поручение: {error}"),
                SessionStatus::Error,
            )
        };
        // Текстовый запрос узнаётся по request_id, голосовая реплика — по своему событию.
        let session_id = self
            .session_by_cycle(AGENT_ROOT_ID, event_id)
            .or_else(|| self.session_of_event(AGENT_ROOT_ID, &user_event));
        let agent_event = format!("{event_id}:agent");
        let Some(session_id) = session_id else {
            return changed
                | self.append_widget_message_once(
                    AGENT_ROOT_ID,
                    MessageRole::Agent,
                    agent_text,
                    agent_event,
                    agent_widgets,
                );
        };
        self.close_cycle(AGENT_ROOT_ID, &session_id, event_id);
        changed
            | self.complete_session(
                AGENT_ROOT_ID,
                &session_id,
                agent_text,
                agent_event,
                agent_widgets,
                status,
            )
    }

    /// Реплика звонка Отделу или Процессу: весь звонок — одна сессия чата.
    pub fn append_call_turn(
        &mut self,
        target_id: &str,
        event_id: &str,
        heard: &str,
        response: &str,
    ) -> bool {
        if heard.trim().is_empty() && response.trim().is_empty() {
            return false;
        }
        let user_event = format!("{event_id}:user");
        let agent_event = format!("{event_id}:agent");
        if [&user_event, &agent_event]
            .iter()
            .any(|event| self.session_of_event(target_id, event).is_some())
        {
            return false;
        }
        // ID реплики — «звонок:номер», поэтому прежние реплики узнаются по началу.
        let call = event_id.rsplit_once(':').map_or(event_id, |(call, _)| call);
        let prefix = format!("{call}:");
        let known = self.chats.get(target_id).and_then(|messages| {
            messages
                .iter()
                .rev()
                .find(|message| {
                    message
                        .event_id
                        .as_deref()
                        .is_some_and(|id| id.starts_with(&prefix))
                })
                .and_then(|message| message.session_id.clone())
        });
        let session_id = match known {
            Some(id) => {
                if !heard.trim().is_empty() {
                    self.name_new_session(target_id, &id, heard);
                }
                id
            }
            None => {
                let title = if heard.trim().is_empty() { NEW_TITLE } else { heard };
                self.begin_session(target_id, SessionInitiator::Voice, title, &[])
            }
        };
        if !heard.trim().is_empty() {
            let mut message = SidebarMessage::new(MessageRole::User, heard.to_owned(), &session_id);
            message.event_id = Some(user_event);
            self.push_message(target_id, message);
        }
        self.complete_session(
            target_id,
            &session_id,
            response.to_owned(),
            agent_event,
            Vec::new(),
            SessionStatus::Done,
        );
        true
    }

    /// Добавить сообщение и краткую локальную активность агента на 250 мс.
    pub fn send_message(&mut self, target_id: &str, target_name: &str) -> bool {
        let text = self.composer.trim().to_owned();
        if text.is_empty() {
            return false;
        }
        let session_id = self.begin_session(target_id, SessionInitiator::User, &text, &[]);
        self.push_message(
            target_id,
            SidebarMessage::new(MessageRole::User, text, &session_id),
        );
        self.composer.clear();
        self.evidence.remove(target_id);
        self.pending_replies.push_back(PendingReply {
            target_id: target_id.to_owned(),
            target_name: target_name.to_owned(),
            session_id,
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
            self.complete_session(
                &pending.target_id,
                &pending.session_id,
                format!("Запрос для «{}» сохранён в чате.", pending.target_name),
                format!("{}:reply", pending.session_id),
                Vec::new(),
                SessionStatus::Done,
            );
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
        let tree_right = if tree_present && !self.tree_hidden { self.tree_width } else { 0.0 };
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

    /// Экран вроде «Сегодня» или развёрнутый чат занимает место карты.
    pub fn covers_map(&self) -> bool {
        self.full || self.meeting_draft.is_none() && self.selected_tree.as_deref().is_some_and(super::model::is_screen_id)
    }

    pub fn shows(&self, screen: &str) -> bool {
        self.meeting_draft.is_none() && self.selected_tree.as_deref() == Some(screen)
    }

    /// Открыто окно, в котором мог остаться недописанный текст.
    pub fn editing_in_window(&self) -> bool {
        self.result_report.is_some() || self.branch_draft.is_some() || self.meeting_draft.is_some() || !self.todo_input.trim().is_empty() || !self.task_input.trim().is_empty()
    }

    pub fn snapshot(&self) -> SidebarSnapshot {
        SidebarSnapshot {
            tree_visible: true,
            process_visible: true,
            pinned: self.pinned,
            tree_width: self.tree_width,
            process_width: self.process_width,
            selected_tree: self.selected_tree.clone(),
            selected_process: self.selected_tree.clone().filter(|id| !super::model::is_root_id(id) && !is_meeting(id) && !super::model::is_screen_id(id)),
            expanded: self.expanded.clone(),
            execution_open: true,
            proof_open: true,
            descriptions: BTreeMap::new(),
            chats: self.chats.clone(),
            sessions: self.sessions.clone(),
            viewed_sessions: self.viewed_sessions.clone(),
            node_configs: self.node_configs.clone(),
            todos: self.todos.clone(),
            poly_description: self.poly_description.clone(),
            claude_own_key: self.claude_own_key,
            poly_executes: self.poly_executes,
            internet_backups: self.internet_backups,
            user_name: Some(self.user_name.trim().to_owned()),
            notes: self.notes.items().clone(),
            note_root: self.notes.disk.root().to_string_lossy().into_owned(),
            note_files: self.notes.disk.paths().clone(),
            metric_ids: self.metric_ids.clone(),
            unread: self.unread.clone(),
            full: self.full,
            tree_hidden: self.tree_hidden,
            meetings: self.meetings.clone(),
        }
    }

    /// Возвращает `true`, если прежняя переписка только что разложена по сессиям.
    pub fn restore(&mut self, snapshot: SidebarSnapshot) -> bool {
        self.pinned = snapshot.pinned;
        // 280 и 400 — прежняя ширина по умолчанию: в ней названия обрывались.
        self.tree_width = if snapshot.tree_width == 280.0 { default_tree_width() } else { snapshot.tree_width.clamp(160.0, 640.0) };
        self.process_width = if snapshot.process_width == 400.0 { default_process_width() } else { snapshot.process_width.clamp(320.0, 720.0) };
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
        self.todos = snapshot.todos;
        self.claude_own_key = snapshot.claude_own_key;
        self.poly_executes = snapshot.poly_executes;
        self.internet_backups = snapshot.internet_backups;
        self.notes.replace(snapshot.notes);
        self.metric_ids = snapshot.metric_ids;
        self.catalog = std::sync::Arc::default();
        self.unread = snapshot.unread;
        self.full = snapshot.full;
        self.tree_hidden = snapshot.tree_hidden;
        self.meetings = snapshot.meetings;
        self.meeting_draft = None;
        self.reply_for = None;
        self.dropped_node = None;
        self.todo_owner = USER_ROOT_ID.to_owned();
        self.todo_input.clear();
        self.todo_query.clear();
        self.result_report = None;
        self.branch_draft = None;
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
        self.migrate_samples();
        self.number_sessions();
        migrated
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
}

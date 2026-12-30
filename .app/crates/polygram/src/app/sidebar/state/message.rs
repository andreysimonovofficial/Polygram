//! Сообщение чата, его карточки и действия.

use super::*;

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
    OpenNote {
        note_id: String,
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

/// Кнопка, которой больше нет, не мешает открыть старую карту.
pub(super) fn known_actions<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Vec<ChatAction>, D::Error> {
    let actions = Vec::<serde_json::Value>::deserialize(from)?;
    Ok(actions
        .into_iter()
        .filter_map(|action| serde_json::from_value(action).ok())
        .collect())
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
        #[serde(deserialize_with = "known_actions")]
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
    pub result: Option<Box<super::super::result_card::ResultCard>>,
}

impl SidebarMessage {
    pub(in super::super) fn new(role: MessageRole, text: String, session_id: &str) -> Self {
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
pub(super) struct PendingReply {
    pub(super) target_id: String,
    pub(super) target_name: String,
    pub(super) session_id: String,
    pub(super) due: Instant,
}

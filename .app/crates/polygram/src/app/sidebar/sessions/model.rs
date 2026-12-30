//! Сессия чата и её состояние.

use super::*;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Running,
    AwaitingHuman,
    Done,
    Error,
}

impl SessionStatus {
    pub fn is_open(self) -> bool {
        matches!(self, Self::Running | Self::AwaitingHuman)
    }
}

/// Кто начал цикл.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionInitiator {
    User,
    Voice,
    Node {
        name: String,
    },
    /// Процесс начал сам или по кнопке «Запустить»; прежде так назывались шаги кристаллов.
    Production,
    /// Реплики узла в Совещании.
    Meeting {
        name: String,
    },
    /// Отдел сам выполняет свой Процесс; какой именно, хранит `source`.
    Work {
        name: String,
    },
    /// Сложное дело, которое Поли отдала своему помощнику на Claude; из какого разговора, хранит `source`.
    Helper,
    /// Служебные уведомления вне цикла.
    System,
    /// Переписка, существовавшая до появления сессий.
    Legacy,
}

impl SessionInitiator {
    pub fn title(&self) -> String {
        match self {
            Self::User => "Вы".to_owned(),
            Self::Voice => "Вы, голосом".to_owned(),
            Self::Node { name } => format!("Узел «{name}»"),
            Self::Meeting { name } => format!("Совещание «{name}»"),
            Self::Work { name } => format!("Процесс «{name}»"),
            Self::Production => "Готовый Запрос".to_owned(),
            Self::Helper => "Поли".to_owned(),
            Self::System => "Система".to_owned(),
            Self::Legacy => "Прежняя переписка".to_owned(),
        }
    }
}

/// Сессия другого чата, из которой пришла задача.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionLink {
    pub target_id: String,
    pub session_id: String,
}

/// Ответ на задачу другого узла.
pub struct Answer {
    pub text: String,
    pub event_id: String,
    pub widgets: Vec<ChatWidget>,
    pub hop: u8,
}

/// Процесс, который Отдел выполняет сам.
pub struct Work {
    pub name: String,
    /// Описание и показатели Процесса: в сессии они нужны один раз.
    pub brief: String,
    pub text: String,
    pub event_id: String,
    pub widgets: Vec<ChatWidget>,
    pub hop: u8,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ChatSession {
    pub id: String,
    /// Номер в чате. Хранится, потому что продолженная сессия Поли меняет место в списке.
    #[serde(default)]
    pub number: u32,
    pub title: String,
    pub initiator: SessionInitiator,
    pub status: SessionStatus,
    #[serde(default)]
    pub started: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<String>,
    /// Запрос к модели или `run_id` производства, который завершит сессию.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle_id: Option<String>,
    /// Запросы к модели без ответа: в сессии Поли их может быть несколько.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_cycles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SessionLink>,
    /// Сообщение, от которого начата ветка: более поздние варианты в её историю не входят.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Последний шаг Claude Code: следующее сообщение этой сессии продолжит его.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude: Option<ClaudeStep>,
    /// Сколько токенов ушло на ответы; `None` — счёта ещё нет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<SessionUsage>,
    /// Отпечаток состояния узла, которое Claude Code уже видел: без изменений оно не повторяется.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub seen_state: String,
    /// Важный шаг, который ждёт кнопки «Разрешить».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<Box<Approval>>,
    /// Задачу дал внешний помощник: без сообщения человека агент здесь только читает.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside: bool,
    #[serde(default)]
    pub archived: bool,
    /// Возвращена из архива вручную: автоматически больше не архивируется.
    #[serde(default)]
    pub keep: bool,
    /// Другой компьютер аккаунта, на котором идёт сессия; пусто — этот.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device: String,
}

impl ChatSession {
    pub fn label(&self) -> String {
        format!("Сессия {}", self.number)
    }

    /// Сессия Процесса, которую Отдел выполняет сам.
    pub fn own_work(&self) -> Option<&SessionLink> {
        self.source
            .as_ref()
            .filter(|_| matches!(self.initiator, SessionInitiator::Work { .. }))
    }

    /// Поручение помощнику Поли: лежит в её чате отдельно от разговора с человеком.
    pub fn of_helper(&self) -> bool {
        matches!(self.initiator, SessionInitiator::Helper)
    }

    /// Идёт рядом с разговором человека и его не заслоняет.
    pub(super) fn is_apart(&self) -> bool {
        self.of_meeting() || self.of_helper()
    }

    pub fn of_meeting(&self) -> bool {
        matches!(self.initiator, SessionInitiator::Meeting { .. })
    }
}

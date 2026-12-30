//! Запрос к Claude и причина его запуска.

use super::*;

/// Ответ Claude Code: сессия и сообщение в ней, от которого можно начать ветку.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct ClaudeStep {
    pub session: String,
    /// Сессия открывается только из своей папки.
    #[serde(default)]
    pub folder: String,
    pub message: String,
    /// Весь расход сессии Claude Code на этом шаге: следующий запуск назовёт его снова.
    #[serde(default)]
    pub total: Usage,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Request {
    pub(super) request_id: String,
    pub(super) target_id: String,
    /// Сессия чата: у каждой своя сессия Claude Code.
    pub(in super::super) chat_session: String,
    /// Сообщение чата, на которое отвечает агент.
    #[serde(default)]
    pub(super) event_id: String,
    pub(super) prompt: String,
    /// Запуск Codex вместо Claude Code.
    #[serde(default)]
    pub(super) codex: bool,
    pub(super) system: String,
    pub(super) folder: String,
    /// Сообщение написал человек: только из его слов агент дополняет Описание.
    #[serde(default)]
    pub(super) from_user: bool,
    pub(super) access: ClaudeAccess,
    #[serde(default)]
    pub(super) autopilot: bool,
    #[serde(default)]
    pub(super) allowed: Vec<String>,
    #[serde(default)]
    pub(super) connections: Vec<String>,
    #[serde(default)]
    pub(super) skills_off: Vec<String>,
    /// Файлы, которые агент записал во время этой работы.
    #[serde(default)]
    pub(super) written: Vec<String>,
    /// Файлы этой сессии, которые агент вправе прочитать: их приложил человек или сделал другой агент.
    #[serde(default)]
    pub(super) attached: Vec<String>,
    /// Реплика Совещания: её тоже ждёт человек.
    #[serde(default)]
    pub(super) meeting: bool,
    /// Даются ли инструменты карты этого Polygram.
    pub(super) map: bool,
    pub(super) server: bool,
    /// Номер в автоматической цепочке передач: она не должна идти бесконечно.
    #[serde(default)]
    pub(super) hop: u8,
    /// Работа уже начата: после перезапуска Polygram её не начинают с нуля.
    #[serde(default)]
    pub(super) started: bool,
    /// Прерванная работа, которую Polygram продолжает сам. Второй обрыв — уже ошибка.
    #[serde(default)]
    pub(super) again: bool,
    /// Ответ человека на важный шаг: Claude Code продолжит ровно с него.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) decision: Option<Decision>,
    /// Сколько ещё можно потратить; решается перед самым запуском.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) budget: Option<u64>,
    /// Расход продолжаемой сессии до запуска; `None` — сессия новая.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) before: Option<Usage>,
    /// Имя собственной папки узла в обычной папке агентов.
    #[serde(default)]
    pub(super) own_folder: String,
    /// Отдел выполняет свой Процесс сам, без помощников.
    #[serde(default)]
    pub(super) alone: bool,
}

/// Одно место из трёх всегда свободно для человека: работы, которые агенты начали сами,
/// занимают не больше двух.
pub(super) fn has_place(running: usize, own_work: usize, from_user: bool) -> bool {
    running < MAX_RUNS && (from_user || own_work + 1 < MAX_RUNS)
}

impl Request {
    pub(crate) fn in_session(&self, target_id: &str, chat_session: &str) -> bool {
        self.target_id == target_id && self.chat_session == chat_session
    }

    /// Человек ждёт эту работу: он написал сообщение или нажал кнопку.
    pub(super) fn by_person(&self) -> bool {
        self.from_user || self.meeting || self.decision.is_some()
    }

    /// Где живёт сессия: одинаковые пути на двух компьютерах — разные места.
    pub(super) fn place(&self) -> String {
        if self.server {
            format!("сервер:{}", self.folder)
        } else {
            self.folder.clone()
        }
    }
}

/// Откуда начинается работа.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Start {
    New,
    /// Сообщение в сессию идущего запуска.
    Continue(String),
    Branch(ClaudeStep),
}

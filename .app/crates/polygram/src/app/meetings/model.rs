//! Совещание: тема, участники, реплики и ход.

use super::*;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    #[default]
    Speech,
    Summary,
    /// Слово за человеком: агент за него не пишет.
    Waiting,
    Failed,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Line {
    pub id: String,
    /// Узел, Поли или сам пользователь.
    pub author: String,
    /// Имя остаётся в разговоре, даже если узел потом удалили.
    pub name: String,
    pub text: String,
    pub time: String,
    pub kind: LineKind,
    /// Участник, которого человек спросил одного; пусто — сказано всем.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub widgets: Vec<ChatWidget>,
    /// Кто утвердил итог; пусто — это ещё предложение.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub approved: String,
}

/// Место участника: его сессия и последняя услышанная реплика.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Seat {
    pub session: String,
    pub heard: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Speak,
    /// Ведущий решает, кому дать слово.
    Lead,
    Sum,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Turn {
    pub node: String,
    pub part: Part,
    /// Сообщение, на которое участник отвечает.
    pub(super) asked: String,
}

/// Обсуждение одного вопроса.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Round {
    /// Кто ещё не говорил.
    pub left: Vec<String>,
    /// Без ведущего: каждый говорит один раз.
    pub(super) solo: bool,
    pub(super) replies: usize,
    pub turn: Option<Turn>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Meeting {
    pub id: String,
    pub topic: String,
    /// Что обсудить и что должно получиться.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub members: Vec<String>,
    /// Кто ведёт порядок; пусто — никто.
    pub chair: String,
    pub messages: Vec<Line>,
    pub seats: BTreeMap<String, Seat>,
    /// Другой компьютер аккаунта, на котором идёт обсуждение; пусто — этот или никакой.
    pub device: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round: Option<Round>,
    /// Убрано из списка в архив; разговор цел.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
}

/// Состав, который человек сейчас отмечает в древе.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Draft {
    /// `None` — новое Совещание.
    pub id: Option<String>,
    pub topic: String,
    pub description: String,
    pub members: Vec<String>,
    pub chair: String,
    /// Поиск по списку участников.
    pub search: String,
}

#[derive(Default)]
pub struct Meetings {
    pub(crate) call: Option<call::Call>,
    pub(crate) call_error: Option<(String, String)>,
    pub(crate) transfer: Option<super::direct::Transfer>,
    /// Вопрос, который Поли передаёт вместе со звонком.
    pub(crate) question: String,
    /// Законченные обсуждения, о которых ещё не сообщили.
    pub(crate) news: Vec<String>,
}

pub(crate) fn is_meeting(id: &str) -> bool {
    id.starts_with(PREFIX)
}

impl Meeting {
    /// Участники и ведущий, если он не участник: так они стоят на экране.
    pub fn people(&self) -> Vec<String> {
        let chair =
            Some(&self.chair).filter(|chair| !chair.is_empty() && !self.members.contains(chair));
        chair.into_iter().chain(&self.members).cloned().collect()
    }

    pub(super) fn push(
        &mut self,
        author: &str,
        name: &str,
        kind: LineKind,
        text: String,
        widgets: Vec<ChatWidget>,
    ) -> String {
        let id = unique_id("line");
        self.messages.push(Line {
            id: id.clone(),
            author: author.to_owned(),
            name: name.to_owned(),
            text,
            time: now_label(),
            kind,
            to: String::new(),
            widgets,
            ..Line::default()
        });
        id
    }

    /// Участники ещё ничего не сказали: ведущего можно сменить.
    pub fn is_fresh(&self) -> bool {
        self.messages
            .iter()
            .all(|line| line.author == USER_ROOT_ID || line.kind == LineKind::Waiting)
    }

    /// Человек ещё не ответил на последний вопрос.
    pub fn waits_for(&self, node: &str) -> bool {
        self.messages
            .iter()
            .rev()
            .find(|line| line.author == node)
            .is_some_and(|line| line.kind == LineKind::Waiting)
    }
}

impl Round {
    /// Кто скажет следующим, если это уже известно.
    pub fn next<'a>(&'a self, chair: &'a str) -> Option<&'a str> {
        match &self.turn {
            Some(Turn {
                part: Part::Speak, ..
            }) => self
                .left
                .first()
                .map(String::as_str)
                .or(Some(chair).filter(|chair| !self.solo && !chair.is_empty())),
            _ => None,
        }
    }
}

//! Совещание: участники с любого уровня древа обсуждают вопрос человека и друг друга.
//!
//! Каждый участник говорит в собственной сессии своего чата, поэтому его доступ, папка, сервер
//! и кнопка «Разрешить» остаются прежними. Очередь слова и итог ведёт Polygram.
//! Решение описано в `docs/DECISIONS/ADR-022-meetings.md`.

pub(crate) mod call;
mod talk;
mod approve;
pub(crate) mod voices;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::id::unique_id;
use super::node_agents::transferable_widgets;
use super::sidebar::model::{user_display_name, SidebarTarget, AGENT_ROOT_ID, USER_ROOT_ID};
use super::sidebar::sessions::{now_label, SessionStatus};
use super::sidebar::state::{ChatWidget, MessageRole, NodeEntityKind};
use super::sidebar::SidebarState;
use super::{persistence, PolygramApp};
use talk::{Lead, Person};

/// Столько ответов звучит на один вопрос, потом ведущий подводит итог.
pub(crate) const MAX_REPLIES: usize = 12;
const PREFIX: &str = "meeting";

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
    /// Задачи, которые предлагает итог.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<approve::Task>,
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
    asked: String,
}

/// Обсуждение одного вопроса.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Round {
    /// Кто ещё не говорил.
    pub left: Vec<String>,
    /// Без ведущего: каждый говорит один раз.
    solo: bool,
    replies: usize,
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
    /// Законченные обсуждения, о которых ещё не сообщили.
    pub(crate) news: Vec<String>,
}

pub(crate) fn is_meeting(id: &str) -> bool {
    id.starts_with(PREFIX)
}

impl Meeting {
    /// Участники и ведущий, если он не участник: так они стоят на экране.
    pub fn people(&self) -> Vec<String> {
        let chair = Some(&self.chair).filter(|chair| !chair.is_empty() && !self.members.contains(chair));
        chair.into_iter().chain(&self.members).cloned().collect()
    }

    fn push(&mut self, author: &str, name: &str, kind: LineKind, text: String, widgets: Vec<ChatWidget>) -> String {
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
        self.messages.iter().all(|line| line.author == USER_ROOT_ID || line.kind == LineKind::Waiting)
    }

    /// Человек ещё не ответил на последний вопрос.
    pub fn waits_for(&self, node: &str) -> bool {
        self.messages.iter().rev().find(|line| line.author == node).is_some_and(|line| line.kind == LineKind::Waiting)
    }
}

impl SidebarState {
    /// Открывает выбор состава: нового Совещания или уже идущего.
    pub fn pick_meeting(&mut self, id: Option<&str>) {
        self.meeting_draft = Some(match id.and_then(|id| self.meetings.get(id)) {
            Some(meeting) => Draft {
                id: Some(meeting.id.clone()),
                topic: meeting.topic.clone(),
                description: meeting.description.clone(),
                members: meeting.members.clone(),
                chair: meeting.chair.clone(),
                search: String::new(),
            },
            None => Draft { chair: AGENT_ROOT_ID.to_owned(), ..Draft::default() },
        });
        // Участников отмечают в древе, поэтому оно остаётся на экране.
        (self.tree_hidden, self.pinned) = (false, true);
    }

    /// Важный шаг участника ждёт «Разрешить».
    pub fn meeting_waits(&self, meeting: &Meeting) -> bool {
        let turn = meeting.round.as_ref().and_then(|round| round.turn.as_ref());
        let seat = turn.and_then(|turn| Some((&turn.node, meeting.seats.get(&turn.node)?)));
        seat.and_then(|(node, seat)| self.session(node, &seat.session)).is_some_and(|session| session.approval.is_some())
    }
}

impl Round {
    /// Кто скажет следующим, если это уже известно.
    pub fn next<'a>(&'a self, chair: &'a str) -> Option<&'a str> {
        match &self.turn {
            Some(Turn { part: Part::Speak, .. }) => {
                self.left.first().map(String::as_str).or(Some(chair).filter(|chair| !self.solo && !chair.is_empty()))
            }
            _ => None,
        }
    }
}

impl PolygramApp {
    /// Имя участника; удалённый узел именем не называется.
    pub(crate) fn person_name(&self, id: &str) -> Option<String> {
        match id {
            AGENT_ROOT_ID => Some("Поли".to_owned()),
            USER_ROOT_ID => Some(user_display_name(&self.sidebar.user_name).to_owned()),
            _ => self.canvas.objects.iter().find(|object| object.id == id).map(|object| object.name.clone()),
        }
    }

    pub(crate) fn is_agent(&self, id: &str) -> bool {
        id == AGENT_ROOT_ID || self.person_name(id).is_some() && self.sidebar.node_entity(id) == NodeEntityKind::Agent
    }

    fn agents_of(&self, meeting: &Meeting) -> Vec<String> {
        meeting.members.iter().filter(|id| self.is_agent(id)).cloned().collect()
    }

    /// Почему выбранным составом начать нельзя.
    pub(crate) fn draft_refusal(&self, draft: &Draft) -> Option<String> {
        // Процесс, который выполняет Отдел, своего голоса не имеет.
        let led = draft.members.iter().find_map(|id| Some((self.person_name(id)?, self.person_name(&self.executor_of(id)?)?)));
        if let Some((process, department)) = led {
            return Some(format!("«{process}» выполняет отдел «{department}». Пригласите сам отдел."));
        }
        let agents = draft.members.iter().filter(|id| self.is_agent(id)).count();
        (agents > MAX_REPLIES).then(|| format!("В Совещании может быть до {MAX_REPLIES} агентов, сейчас {agents}."))
    }

    /// «Начать» и «Готово».
    pub(crate) fn save_draft(&mut self) {
        let Some(draft) = self.sidebar.meeting_draft.take() else { return };
        if draft.members.is_empty() || self.draft_refusal(&draft).is_some() {
            self.sidebar.meeting_draft = Some(draft);
            return;
        }
        let id = draft.id.clone().unwrap_or_else(|| unique_id(PREFIX));
        let topic = draft.topic.split_whitespace().collect::<Vec<_>>().join(" ");
        let meeting = self.sidebar.meetings.entry(id.clone()).or_insert_with(|| Meeting { id: id.clone(), ..Meeting::default() });
        if !topic.is_empty() {
            meeting.topic = topic;
        } else if meeting.topic.is_empty() {
            meeting.topic = "Совещание".to_owned();
        }
        meeting.description = draft.description.trim().to_owned();
        meeting.members = draft.members;
        meeting.chair = draft.chair;
        let people = meeting.people();
        if let Some(round) = &mut meeting.round {
            round.left.retain(|node| people.contains(node));
        }
        // Говорящего могли убрать из состава.
        let speaker = meeting.round.as_ref().and_then(|round| round.turn.as_ref()).map(|turn| turn.node.clone());
        if speaker.is_some_and(|node| !people.contains(&node)) {
            self.skip_turn(&id);
        }
        self.select_node(&id);
        persistence::save_now(self);
    }

    /// Слово человека прерывает спор и начинает новый круг.
    pub(crate) fn say_in_meeting(&mut self, id: &str, text: &str, to: Option<&str>) {
        let text = text.trim();
        if text.is_empty() || !self.sidebar.meetings.contains_key(id) {
            return;
        }
        self.stop_round(id);
        let name = self.person_name(USER_ROOT_ID).unwrap_or_default();
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            meeting.push(USER_ROOT_ID, &name, LineKind::Speech, text.to_owned(), Vec::new());
            if let (Some(line), Some(to)) = (meeting.messages.last_mut(), to) {
                line.to = to.to_owned();
            }
        }
        self.start_round(id, to);
        persistence::save_now(self);
    }

    fn start_round(&mut self, id: &str, to: Option<&str>) {
        let Some(meeting) = self.sidebar.meetings.get(id) else { return };
        let asked: Vec<String> = meeting.people().into_iter().filter(|node| match to {
            Some(to) => node == to,
            None => meeting.members.contains(node),
        }).collect();
        // За любого человека, даже за узел с ролью «Я», отвечает человек: агент его слов не придумывает.
        let people: Vec<(String, String)> = asked
            .iter()
            .filter(|node| !self.is_agent(node))
            .filter_map(|node| Some((node.clone(), self.person_name(node)?)))
            .collect();
        let left: Vec<String> = asked.into_iter().filter(|node| self.is_agent(node)).collect();
        let solo = to.is_some() || meeting.chair.is_empty() || left.len() < 2;
        let Some(meeting) = self.sidebar.meetings.get_mut(id) else { return };
        for (node, name) in people {
            if !meeting.waits_for(&node) {
                meeting.push(&node, &name, LineKind::Waiting, String::new(), Vec::new());
            }
        }
        meeting.device.clear();
        meeting.round = (!left.is_empty()).then(|| Round { left, solo, ..Round::default() });
    }

    /// Ведущего меняют, пока участники не начали говорить.
    pub(crate) fn set_chair(&mut self, id: &str, chair: String) {
        let Some(meeting) = self.sidebar.meetings.get_mut(id).filter(|meeting| meeting.is_fresh()) else { return };
        let alone = meeting.messages.last().is_some_and(|line| !line.to.is_empty());
        if let Some(round) = &mut meeting.round {
            round.solo = alone || chair.is_empty();
        }
        meeting.chair = chair;
        persistence::save_now(self);
    }

    /// Узел перетащили в разговор: он становится участником.
    pub(crate) fn invite(&mut self, id: &str, node: &str) {
        self.sidebar.pick_meeting(Some(id));
        if let Some(draft) = &mut self.sidebar.meeting_draft {
            if !draft.members.iter().any(|member| member == node) {
                draft.members.push(node.to_owned());
            }
        }
        self.save_draft();
    }

    /// Ответ другого человека вписывает пользователь. Участники на него откликаются.
    pub(crate) fn answer_for_person(&mut self, id: &str, node: &str, text: &str) {
        let Some(name) = self.person_name(node).filter(|_| !text.trim().is_empty()) else { return };
        let Some(meeting) = self.sidebar.meetings.get_mut(id) else { return };
        meeting.push(node, &name, LineKind::Speech, text.trim().to_owned(), Vec::new());
        if meeting.round.is_none() && !meeting.chair.is_empty() {
            let meeting = meeting.clone();
            let agents = self.agents_of(&meeting);
            let round = match agents.len() {
                0 => None,
                1 => Some(Round { left: agents, solo: true, ..Round::default() }),
                _ => Some(Round::default()),
            };
            if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
                meeting.round = round;
            }
        }
        persistence::save_now(self);
    }

    /// «Остановить»: сказанное остаётся, говорящий замолкает.
    pub(crate) fn stop_round(&mut self, id: &str) {
        self.hush_meeting(id);
        self.skip_turn(id);
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            meeting.round = None;
        }
    }

    fn skip_turn(&mut self, id: &str) {
        let Some(meeting) = self.sidebar.meetings.get_mut(id) else { return };
        let Some(turn) = meeting.round.as_mut().and_then(|round| round.turn.take()) else { return };
        let session = meeting.seats.get(&turn.node).map(|seat| seat.session.clone()).unwrap_or_default();
        self.stop_session(&turn.node, &session);
    }

    /// Останавливает работу одной сессии, какая бы модель её ни вела.
    fn stop_session(&mut self, node: &str, session: &str) {
        self.stop_claude_session(node, session);
        self.refuse_step(node, session);
        let cycles = self.sidebar.session(node, session).map(|session| session.open_cycles.clone()).unwrap_or_default();
        for cycle in cycles {
            self.voice.cancel_text_request(&cycle);
            self.sidebar.close_cycle(node, session, &cycle);
        }
        if self.sidebar.session(node, session).is_some_and(|session| session.status.is_open()) {
            let event = unique_id("stopped");
            self.sidebar.complete_session(node, session, "Работа остановлена.".to_owned(), event, Vec::new(), SessionStatus::Error);
        }
    }

    pub(crate) fn tick_meetings(&mut self) {
        self.tick_meeting_call();
        let active: Vec<String> =
            self.sidebar.meetings.values().filter(|meeting| meeting.round.is_some()).map(|meeting| meeting.id.clone()).collect();
        for id in active {
            if self.move_on(&id) {
                persistence::save_now(self);
            }
        }
    }

    /// Один шаг обсуждения. Возвращает `true`, если что-то изменилось.
    fn move_on(&mut self, id: &str) -> bool {
        let Some(meeting) = self.sidebar.meetings.get(id) else { return false };
        let Some(round) = meeting.round.clone() else { return false };
        if let Some(turn) = &round.turn {
            return self.take_answer(id, turn);
        }
        // В звонке следующий готовит слова, пока звучит предыдущий, но не дальше.
        if self.call_is_ahead(id) {
            return false;
        }
        let meeting = meeting.clone();
        let mut left = round.left.clone();
        while !left.is_empty() {
            let node = left.remove(0);
            if self.is_agent(&node) && round.replies < MAX_REPLIES {
                return self.give_word(id, node, Part::Speak, left, round.replies);
            }
        }
        let others = self.agents_of(&meeting).into_iter().filter(|node| *node != meeting.chair).count();
        if round.solo || !self.is_agent(&meeting.chair) || others == 0 {
            self.end_round(id);
            return true;
        }
        let part = if round.replies < MAX_REPLIES { Part::Lead } else { Part::Sum };
        self.give_word(id, meeting.chair, part, Vec::new(), round.replies)
    }

    fn end_round(&mut self, id: &str) {
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            meeting.round = None;
            self.meetings.news.push(id.to_owned());
        }
    }

    /// Собирает для участника всё, чего он ещё не слышал, и запускает его ответ.
    fn give_word(&mut self, id: &str, node: String, part: Part, left: Vec<String>, replies: usize) -> bool {
        let Some(meeting) = self.sidebar.meetings.get(id).cloned() else { return false };
        let person = |id: &String| Some(Person { id: id.clone(), name: self.person_name(id)?, human: !self.is_agent(id) });
        let Some(me) = person(&node) else {
            self.end_round(id);
            return true;
        };
        let people: Vec<Person> = meeting.people().iter().filter_map(person).collect();
        let choice: Vec<&Person> = people.iter().filter(|other| other.id != node && meeting.members.contains(&other.id)).collect();
        let seat = meeting.seats.get(&node).cloned().unwrap_or_default();
        let known = self.sidebar.session(&node, &seat.session).is_some();
        let from = meeting.messages.iter().position(|line| known && line.id == seat.heard).map_or(0, |index| index + 1);
        // Свои слова участник помнит сам. На личный вопрос он отвечает, видя весь разговор.
        let alone = meeting.messages.last().is_some_and(|line| line.to == node);
        let new = if alone {
            meeting.messages.iter().collect()
        } else {
            meeting.messages[from..].iter().filter(|line| !known || line.author != node).collect()
        };
        let user = self.person_name(USER_ROOT_ID).unwrap_or_default();
        let waiting = people.iter().filter(|person| person.human && meeting.waits_for(&person.id)).collect();
        // Узлы, которые упомянули в разговоре, нужны вместе с их цифрами.
        let mut shown = meeting.people();
        let said = meeting.messages.iter().rev().take(20).map(|line| line.text.as_str()).collect::<Vec<_>>().join(" ");
        let named = said.split('#').skip(1).map(|rest| rest.chars().take_while(|sign| sign.is_alphanumeric()).collect::<String>());
        shown.extend(named.filter(|id| !id.is_empty()));
        let text = talk::prompt(&talk::Turn {
            topic: &meeting.topic,
            description: &meeting.description,
            user: &user,
            facts: self.map_facts(&shown),
            waiting,
            me: &me,
            people: &people,
            chair: &self.person_name(&meeting.chair).unwrap_or_default(),
            new,
            part,
            choice,
            left: MAX_REPLIES - replies.min(MAX_REPLIES),
            workers: self.workers(&meeting.people()),
            call: self.in_meeting_call(id),
            introduce: part == Part::Speak && self.introduces(id, &node),
        });
        let session = self.sidebar.meeting_session(&node, &seat.session, &meeting.topic);
        let asked = unique_id("word");
        self.sidebar.ask_in_session(&node, &session, id, text, asked.clone());
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            let heard = meeting.messages.last().map(|line| line.id.clone()).unwrap_or_default();
            meeting.seats.insert(node.clone(), Seat { session, heard });
            if let Some(round) = &mut meeting.round {
                round.left = left;
                round.replies = replies + usize::from(part == Part::Speak);
                round.turn = Some(Turn { node: node.clone(), part, asked });
            }
        }
        // Ошибка запуска закрывает сессию, её заметит следующая проверка.
        let _ = self.queue_node_agent_reply(&node, 0);
        true
    }

    /// Ответ говорящего, когда он готов.
    fn take_answer(&mut self, id: &str, turn: &Turn) -> bool {
        let Some(meeting) = self.sidebar.meetings.get(id) else { return false };
        let seat = meeting.seats.get(&turn.node).cloned().unwrap_or_default();
        let session = self.sidebar.session(&turn.node, &seat.session);
        if session.is_some_and(|session| session.status.is_open()) {
            self.speak_beginning(id, turn);
            return false;
        }
        let failed = session.is_none_or(|session| session.status == SessionStatus::Error);
        let messages = self.sidebar.chats.get(&turn.node).map_or(&[][..], Vec::as_slice);
        let after = messages.iter().rposition(|message| message.event_id.as_deref() == Some(&turn.asked)).unwrap_or(messages.len());
        let answer = messages[after..]
            .iter()
            .rfind(|message| message.role == MessageRole::Agent && message.session_id.as_deref() == Some(&seat.session));
        let (text, widgets) = answer.map(|answer| (answer.text.clone(), transferable_widgets(answer.widgets.clone()))).unwrap_or_default();
        let name = self.person_name(&turn.node).unwrap_or_default();
        let choice: Vec<Person> = meeting
            .members
            .iter()
            .filter(|other| **other != turn.node)
            .filter_map(|id| Some(Person { name: self.person_name(id)?, id: id.clone(), human: !self.is_agent(id) }))
            .collect();
        let text = talk::without_name(&text, &name);
        let (workers, user) = (self.workers(&meeting.people()), self.user_shown());
        let Some(meeting) = self.sidebar.meetings.get_mut(id) else { return false };
        let Some(round) = &mut meeting.round else { return false };
        round.turn = None;
        if failed || text.is_empty() {
            meeting.push(&turn.node, &name, LineKind::Failed, text, Vec::new());
            // Без ведущего обсуждению некому дать слово.
            if turn.part != Part::Speak {
                self.end_round(id);
            }
            return true;
        }
        let mut waits = None;
        let (kind, text) = match turn.part {
            Part::Speak => (LineKind::Speech, text),
            Part::Lead | Part::Sum => match talk::lead(&text, &choice.iter().collect::<Vec<_>>()) {
                Lead::Word(said, node) if turn.part == Part::Lead => {
                    if choice.iter().any(|person| person.human && person.id == node) {
                        waits = Some(node);
                    } else {
                        round.left = vec![node];
                    }
                    (LineKind::Speech, said)
                }
                // Забытая команда не превращает реплику в итог: его попросят отдельно, и Совещание не зависнет.
                Lead::Unclear(said) if turn.part == Part::Lead => {
                    round.replies = MAX_REPLIES;
                    (LineKind::Speech, said)
                }
                Lead::Word(said, _) | Lead::Summary(said) | Lead::Unclear(said) => (LineKind::Summary, said),
            },
        };
        let (text, tasks) = if kind == LineKind::Summary { approve::split(&text, &workers, &user) } else { (text, Vec::new()) };
        if !text.is_empty() || !tasks.is_empty() {
            let line = meeting.push(&turn.node, &name, kind, text.clone(), widgets);
            if let Some(last) = meeting.messages.last_mut() {
                last.tasks = tasks;
            }
            let rest = self.unspoken(&turn.asked, &text).to_owned();
            self.speak_line(id, &turn.node, &line, &rest);
            if kind == LineKind::Summary {
                if let Some(who) = self.approves_alone(&turn.node) {
                    let _ = self.approve_summary(id, &line, &who);
                }
            }
        }
        if let Some(person) = waits {
            // Напомнили человеку: обсуждение продолжится с его ответом.
            let name = self.person_name(&person).unwrap_or_default();
            if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
                meeting.push(&person, &name, LineKind::Waiting, String::new(), Vec::new());
            }
            self.end_round(id);
            return true;
        }
        if kind == LineKind::Summary {
            self.end_round(id);
        }
        true
    }

    /// Важный шаг говорящего ждёт кнопки «Разрешить»: вопрос виден прямо в Совещании.
    pub(crate) fn meeting_question(&self, id: &str) -> Option<(String, String, Vec<ChatWidget>)> {
        let meeting = self.sidebar.meetings.get(id)?;
        let turn = meeting.round.as_ref()?.turn.as_ref()?;
        let seat = meeting.seats.get(&turn.node)?;
        self.sidebar.session(&turn.node, &seat.session)?.approval.as_ref()?;
        let messages = self.sidebar.chats.get(&turn.node)?;
        let asked = messages.iter().rfind(|message| {
            message.session_id.as_deref() == Some(&seat.session) && message.role == MessageRole::Agent
        })?;
        Some((turn.node.clone(), asked.text.clone(), asked.widgets.clone()))
    }

    /// Что сейчас делает говорящий и часть уже написанного ответа.
    pub(crate) fn meeting_progress(&self, id: &str) -> (Option<String>, Option<String>) {
        let turn = |meeting: &Meeting| Some((meeting.round.as_ref()?.turn.clone()?, meeting.seats.clone()));
        let Some((turn, seats)) = self.sidebar.meetings.get(id).and_then(turn) else { return (None, None) };
        let session = seats.get(&turn.node).map(|seat| seat.session.as_str()).unwrap_or_default();
        let activity = self.claude.activity(&turn.node, session);
        let partial = self.claude.partial_answer(&turn.node, session).or_else(|| self.voice.partial_answer(&turn.node));
        let partial = partial.map(|text| if turn.part == Part::Speak { text.to_owned() } else { talk::visible(text) });
        let partial = partial.filter(|text| !text.is_empty());
        (activity, partial)
    }

    pub(crate) fn meeting_target(&self, id: &str) -> Option<SidebarTarget> {
        if id == AGENT_ROOT_ID {
            return Some(SidebarTarget::poly());
        }
        self.canvas.objects.iter().find(|object| object.id == id).and_then(SidebarTarget::from_object)
    }
}

#[cfg(test)]
mod tests;

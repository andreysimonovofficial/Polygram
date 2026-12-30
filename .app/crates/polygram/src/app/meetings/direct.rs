//! Звонок с одним Отделом или Процессом, за который отвечает Claude.
//!
//! Он устроен как Совещание с одним участником: слова человека распознаёт общий звонок, а ответ
//! звучит по мере того, как агент его пишет. Решение описано в `docs/DECISIONS/ADR-041-calls-with-departments.md`.

use std::time::{Duration, Instant};

use serde_json::{json, Value as JsonValue};

use super::{persistence, Meeting, PolygramApp, SidebarTarget, AGENT_ROOT_ID};

const DIRECT: &str = "meeting-call-";
/// Столько Поли прощается, прежде чем звонок перейдёт к другому.
const FAREWELL: Duration = Duration::from_secs(3);
const FAREWELL_LIMIT: Duration = Duration::from_secs(12);

/// Поли соединяет человека с тем, кого он согласился набрать.
pub(crate) struct Transfer {
    node: String,
    question: String,
    since: Instant,
    /// Человек говорит с Поли голосом: если он положит трубку, набирать уже некого.
    by_voice: bool,
}

impl Meeting {
    /// Разговор с одним собеседником, а не Совещание.
    pub fn is_direct(&self) -> bool {
        self.id.starts_with(DIRECT) && self.members.len() == 1
    }
}

impl PolygramApp {
    pub(crate) fn answers_by_claude(&self, node: &str) -> bool {
        node != AGENT_ROOT_ID
            && self.is_agent(node)
            && self.sidebar.node_config(node).claude.enabled
    }

    /// Кнопка «Звонок» в чате узла, за который отвечает Claude: набирает его или кладёт трубку.
    pub(crate) fn toggle_direct_call(&mut self, node: &str, question: &str) {
        let id = format!("{DIRECT}{node}");
        if self.in_meeting_call(&id) {
            self.end_meeting_call();
            return;
        }
        if self.calls_off(node) {
            return;
        }
        let topic = self.person_name(node).unwrap_or_default();
        let meeting = self
            .sidebar
            .meetings
            .entry(id.clone())
            .or_insert_with(|| Meeting {
                id: id.clone(),
                ..Meeting::default()
            });
        meeting.topic = format!("Звонок: {topic}");
        if meeting.members.is_empty() {
            meeting.members.push(node.to_owned());
        }
        self.select_node(&id);
        self.sidebar.pinned = true;
        self.meetings.question = question.to_owned();
        self.start_meeting_call(&id);
    }

    /// Первые слова собеседника звучат сразу, пока Claude запускается.
    pub(super) fn greet_directly(&mut self, id: &str, node: &str) {
        let question = std::mem::take(&mut self.meetings.question);
        let name = self.person_name(node).unwrap_or_default();
        let text = if question.is_empty() {
            format!("{name}. Слушаю Вас.")
        } else {
            self.say_in_meeting(id, &format!("Поли передала: {question}"), None);
            format!("{name}. Вопрос у меня, думаю над ответом.")
        };
        self.speak_line(id, node, "greeting", &text);
    }

    /// Команда Поли: набрать того, с кем человек согласился поговорить.
    pub(crate) fn call_by_poly(&mut self, node: &str, question: &str) -> Result<JsonValue, String> {
        let session = self.poly_session();
        let by_voice = self.voice.calls_poly();
        if !by_voice && !self.poly_speaks_for_person(&session) {
            return Err("Звонок начинают только по согласию человека.".to_owned());
        }
        let led = self.executor_of(node);
        let who = led.as_deref().unwrap_or(node);
        let name = self
            .person_name(who)
            .filter(|_| who != AGENT_ROOT_ID)
            .ok_or("Такого Отдела или Процесса на карте нет.")?;
        if !self.is_agent(who) {
            return Err(format!("За «{name}» отвечает человек, набрать некого. Предложи нанять туда агента: change_setting executor=claude."));
        }
        if self.calls_off(who) {
            return Err(format!(
                "«{name}» не принимает звонки. Включить их может человек или ты по его просьбе."
            ));
        }
        self.meetings.transfer = Some(Transfer {
            node: who.to_owned(),
            question: question.trim().to_owned(),
            since: Instant::now(),
            by_voice,
        });
        Ok(json!({
            "connecting_to": name,
            "message": format!("Скажи только «Соединяю: {name}» и больше ничего. Твой разговор закончится сам, дальше ответит собеседник.")
        }))
    }

    /// Поли договорила — отвечает собеседник.
    pub(super) fn tick_transfer(&mut self) {
        let Some(transfer) = &self.meetings.transfer else {
            return;
        };
        let waited = transfer.since.elapsed();
        if transfer.by_voice {
            if !self.voice.calls_poly() {
                self.meetings.transfer = None;
                return;
            }
            if waited < FAREWELL || self.voice.speaks() && waited < FAREWELL_LIMIT {
                return;
            }
        }
        let Some(transfer) = self.meetings.transfer.take() else {
            return;
        };
        let target = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == transfer.node)
            .and_then(SidebarTarget::from_object);
        let Some(target) = target else { return };
        self.meetings.question = transfer.question;
        self.select_node(&target.id);
        self.toggle_call(&target);
        persistence::save_now(self);
    }

    #[cfg(test)]
    pub(super) fn hurry_transfer(&mut self) {
        if let Some(transfer) = &mut self.meetings.transfer {
            transfer.by_voice = false;
        }
    }
}

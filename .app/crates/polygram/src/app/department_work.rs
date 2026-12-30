//! Отдел сам выполняет свои Процессы: работает в своём чате, ответ приходит в чат Процесса.
//!
//! Решение описано в `docs/DECISIONS/ADR-030-department-executor.md`.

use polygram_core::NodeKind;

use super::{
    id::unique_id,
    node_agents::transferable_widgets,
    persistence,
    sidebar::{
        sessions::{SessionLink, SessionStatus, Work},
        state::{MessageRole, NodeEntityKind},
    },
    PolygramApp,
};

pub(crate) const NO_DEPARTMENT: &str =
    "Процесс лежит вне отдела. Перенесите его в отдел или выберите другого исполнителя.";

impl PolygramApp {
    pub(crate) fn parent_department(&self, process_id: &str) -> Option<String> {
        let process = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == process_id && object.kind == NodeKind::Process)?;
        process.parent.clone()
    }

    /// Отдел, который сам выполняет этот Процесс.
    pub(crate) fn executor_of(&self, process_id: &str) -> Option<String> {
        (self.sidebar.node_entity(process_id) == NodeEntityKind::Department)
            .then(|| self.parent_department(process_id))
            .flatten()
    }

    /// Работу Процесса начинает Polygram: её выполняет агент узла или агент его Отдела.
    pub(crate) fn runs_by_agent(&self, process_id: &str) -> bool {
        match self.sidebar.node_entity(process_id) {
            NodeEntityKind::Agent => true,
            NodeEntityKind::Department => self
                .executor_of(process_id)
                .is_some_and(|id| self.sidebar.node_entity(&id) == NodeEntityKind::Agent),
            NodeEntityKind::Me | NodeEntityKind::Human => false,
        }
    }

    /// Отдел работает как один человек: пока открыт один Процесс, следующий ждёт.
    pub(crate) fn executor_is_busy(&self, process_id: &str) -> bool {
        let Some(department) = self.executor_of(process_id) else {
            return false;
        };
        self.sidebar
            .chat_sessions(&department)
            .iter()
            .any(|session| {
                session.status.is_open()
                    && session
                        .own_work()
                        .is_some_and(|link| link.target_id != process_id)
            })
    }

    /// Отдел остановился на вопросе человеку, выполняя этот Процесс.
    pub(crate) fn executor_asks(&self, process_id: &str) -> bool {
        let Some(department) = self.executor_of(process_id) else {
            return false;
        };
        self.sidebar
            .chat_sessions(&department)
            .iter()
            .any(|session| {
                session.status == SessionStatus::AwaitingHuman
                    && session
                        .own_work()
                        .is_some_and(|link| link.target_id == process_id)
            })
    }

    /// Передаёт Отделу последнее сообщение из чата Процесса. Связанные Процессы Отдел ведёт в одной сессии.
    pub(super) fn hand_to_department(&mut self, process_id: &str, hop: u8) -> Result<bool, String> {
        let Some(incoming) = self
            .sidebar
            .chats
            .get(process_id)
            .and_then(|messages| messages.last())
            .cloned()
        else {
            return Ok(false);
        };
        if incoming.role != MessageRole::User {
            return Ok(false);
        }
        let session_id = incoming.session_id.clone().unwrap_or_default();
        let Some(department) = self.executor_of(process_id) else {
            let text = format!("Работа не началась: {NO_DEPARTMENT}");
            self.sidebar.complete_session(
                process_id,
                &session_id,
                text,
                unique_id("no-department"),
                Vec::new(),
                SessionStatus::Error,
            );
            return Err(NO_DEPARTMENT.to_owned());
        };
        let link = SessionLink {
            target_id: process_id.to_owned(),
            session_id: session_id.clone(),
        };
        let outside = self
            .sidebar
            .session(process_id, &session_id)
            .is_some_and(|session| session.outside);
        let work = Work {
            name: self.person_name(process_id).unwrap_or_default(),
            brief: self.work_brief(process_id, &session_id),
            text: incoming.text,
            event_id: unique_id("department-work"),
            widgets: transferable_widgets(incoming.widgets),
            hop,
        };
        let session =
            self.sidebar
                .append_work(&department, link, &self.producers(process_id), work);
        if outside {
            self.sidebar.mark_outside(&department, &session);
        }
        if self.sidebar.node_entity(&department).is_person() {
            return Ok(false);
        }
        let queued = self.queue_node_agent_reply(&department, hop);
        if queued.is_err() {
            self.deliver_work(&department, &session);
        }
        queued
    }

    /// То, что Процесс знал бы о себе сам: описание, показатели, навыки и память.
    fn work_brief(&self, process_id: &str, session_id: &str) -> String {
        let process = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == process_id);
        let (name, description) = process.map_or(("", ""), |process| {
            (process.name.as_str(), process.description.trim())
        });
        let mut brief = format!(
            "Процесс «{name}» (#{process_id}) выполняешь ты сам, как один исполнитель: никому его не передавай и помощников не запускай. \
             Делай только этот Процесс. Следующий связанный Процесс Polygram пришлёт сам, когда этот результат примут. \
             Твой ответ появится в чате Процесса. Результат отмечай через mark_result с object_id «{process_id}».\n\
             ОПИСАНИЕ ПРОЦЕССА — главная инструкция для этой работы:\n{}\n{}\nПОКАЗАТЕЛИ:\n{}",
            if description.is_empty() { "Не задано" } else { description },
            self.ready_when(process_id),
            process.map(|process| self.metric_lines(process)).unwrap_or_default(),
        );
        brief.push_str(&format!("\n{}\n", self.experience(process_id)));
        brief
    }

    /// Ответ Отдела становится ответом Процесса. `false` — это была не его собственная работа.
    pub(super) fn deliver_work(&mut self, department: &str, session_id: &str) -> bool {
        let Some(session) = self.sidebar.session(department, session_id) else {
            return false;
        };
        let Some(link) = session.own_work().cloned() else {
            return false;
        };
        let status = session.status;
        // Закрытую сессию Процесса открывает новая отметка результата: остальной разговор остаётся у Отдела.
        let waits = self
            .sidebar
            .session(&link.target_id, &link.session_id)
            .is_some_and(|session| session.status.is_open());
        if status.is_open() || !waits {
            return true;
        }
        let person = self.sidebar.node_entity(department).is_person();
        let messages = self
            .sidebar
            .chats
            .get(department)
            .map_or(&[][..], Vec::as_slice);
        let answer = messages.iter().rfind(|message| {
            message.session_id.as_deref() == Some(session_id)
                && message.source_id.is_none()
                && (person || message.role == MessageRole::Agent)
        });
        let (text, event, widgets) = answer.map_or_else(Default::default, |message| {
            (
                message.text.clone(),
                message.event_id.clone().unwrap_or_default(),
                transferable_widgets(message.widgets.clone()),
            )
        });
        self.sidebar.complete_session(
            &link.target_id,
            &link.session_id,
            text,
            format!("work:{event}"),
            widgets,
            status,
        );
        self.return_answer(&link.target_id, &link.session_id);
        persistence::save_now(self);
        true
    }

    /// Последнее сообщение Отделу написал человек в чате Процесса.
    pub(super) fn person_wrote_to_process(&self, department: &str, session_id: &str) -> bool {
        let link = self
            .sidebar
            .session(department, session_id)
            .and_then(|session| session.own_work());
        link.is_some_and(|link| {
            let messages = self
                .sidebar
                .chats
                .get(&link.target_id)
                .into_iter()
                .flatten();
            let mut messages =
                messages.filter(|message| message.session_id.as_deref() == Some(&link.session_id));
            messages
                .rfind(|message| message.role == MessageRole::User)
                .is_some_and(|message| message.source_id.is_none())
        })
    }

    /// Отдел исполняет только свои Процессы.
    pub(crate) fn check_executor(&self, id: &str, entity: NodeEntityKind) -> Result<(), String> {
        if entity == NodeEntityKind::Department && self.parent_department(id).is_none() {
            return Err(
                "Отдел может выполнять только процесс, который лежит внутри него.".to_owned(),
            );
        }
        Ok(())
    }
}

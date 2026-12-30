//! Что сейчас с работой Процесса: для строки в чате и для агентов.

use chrono::{DateTime, Utc};
use polygram_core::{types::local_clock, EntryIx, MetricValue, NodeKind, StatusCode};
use serde_json::{json, Value as JsonValue};

use crate::app::{
    sidebar::{
        result_report::with_unit,
        sessions::{SessionInitiator, SessionStatus},
        state::ChatWidget,
    },
    PolygramApp,
};

const ANSWER_LIMIT: usize = 1_000;

/// Строка работы Процесса над его чатом.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RunLine {
    pub text: String,
    pub state: RunState,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RunState {
    Waiting,
    Working,
    Paused,
    /// Паузу поставили Отделу выше, здесь её не снять.
    PausedAbove,
    Failed,
    /// Не указано, что должно получиться: такой Процесс не запускается.
    NoResult,
}

/// «завтра в 09:00»
fn when(moment: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let time = moment.format("%H:%M");
    match (moment.date_naive() - now.date_naive()).num_days() {
        0 => format!("сегодня в {time}"),
        1 => format!("завтра в {time}"),
        _ => format!("{} в {time}", moment.format("%d.%m.%Y")),
    }
}

impl PolygramApp {
    pub(crate) fn run_line(&self, process_id: &str) -> Option<RunLine> {
        let process = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == process_id)?;
        let line = |state, text: String| Some(RunLine { text, state });
        if let (Some(id), Some(_)) = (
            self.executor_of(process_id),
            self.sidebar.running_start(process_id),
        ) {
            let department = self.person_name(&id).unwrap_or_default();
            let text = if self.executor_asks(process_id) {
                format!("Отдел «{department}» ждёт Вашего ответа в своём чате")
            } else {
                format!("Выполняет отдел «{department}»")
            };
            return line(RunState::Working, text);
        }
        if process.kind != NodeKind::Process
            || process.requests.is_empty()
            || !self.runs_by_agent(process_id)
        {
            return None;
        }
        if let Some(status) = self.sidebar.running_start(process_id) {
            let waits = status == SessionStatus::AwaitingHuman;
            return line(
                RunState::Working,
                if waits {
                    "Ждёт Вашего ответа"
                } else {
                    "Работает…"
                }
                .to_owned(),
            );
        }
        if !self.has_result(process_id) {
            return line(
                RunState::NoResult,
                "Не начнёт работу: укажите на карте его Результат".to_owned(),
            );
        }
        if self.runs.data.paused.contains(process_id) {
            return line(RunState::Paused, "На паузе".to_owned());
        }
        if self.is_object_paused(process_id) {
            return line(
                RunState::PausedAbove,
                "На паузе вместе с отделом".to_owned(),
            );
        }
        if self.waits_for_executor(process_id) {
            return line(
                RunState::Waiting,
                "Начнёт, когда отдел закончит другой процесс".to_owned(),
            );
        }
        let last = self.sidebar.last_start(process_id);
        if last.is_some_and(|session| session.status == SessionStatus::Error) {
            return line(
                RunState::Failed,
                "Последняя работа не получилась".to_owned(),
            );
        }
        line(
            RunState::Waiting,
            format!("Начнёт сам: {}", self.start_condition(process_id)),
        )
    }

    /// Чего ждёт Процесс, чтобы начать самому.
    fn start_condition(&self, process_id: &str) -> String {
        let (hierarchy, values) = (self.engine.hierarchy(), self.engine.values());
        let now = local_clock(Utc::now());
        let process = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == process_id);
        let waits: Vec<String> = process
            .into_iter()
            .flat_map(|object| &object.requests)
            .filter(|entry| values.status[entry.ix as usize] != StatusCode::Ok)
            .map(|entry| {
                let ix = EntryIx(entry.ix);
                let unit = &hierarchy
                    .metric_def(hierarchy.object_metric(ix).metric_def)
                    .unit;
                match &values.required[ix.idx()] {
                    MetricValue::Repeat(repeat) => when(repeat.next, now),
                    MetricValue::Date(moment) => when(*moment, now),
                    MetricValue::Deadline(_) => format!("«{}», срок уже прошёл", entry.title),
                    required if required.as_f64().is_some() => {
                        let fact = values.value[ix.idx()].to_string();
                        format!(
                            "«{}», есть {fact} из {}",
                            entry.title,
                            with_unit(required, unit).trim()
                        )
                    }
                    _ => format!("«{}»", entry.title),
                }
            })
            .collect();
        match waits.as_slice() {
            [] => "когда изменится Запрос".to_owned(),
            [one] => one.clone(),
            [one, two] => format!("{one} и {two}"),
            [one, two, rest @ ..] => format!("{one}, {two} и ещё {}", rest.len()),
        }
    }

    pub(crate) fn execution_status(&self, object_id: Option<&str>) -> JsonValue {
        let ids = match object_id {
            Some(id) => self.processes_within(id),
            None => {
                let processes = self
                    .canvas
                    .objects
                    .iter()
                    .filter(|object| object.kind == NodeKind::Process);
                processes.map(|object| object.id.clone()).collect()
            }
        };
        let processes: Vec<JsonValue> = ids.iter().map(|id| self.process_status(id)).collect();
        json!({
            "object_id": object_id,
            "processes": processes,
            "truth_rule": "Запуск ещё не результат. Работа закончена, только если у last_run status=done; при status=error назови причину из answer.",
        })
    }

    fn process_status(&self, id: &str) -> JsonValue {
        let sessions = self.sidebar.chat_sessions(id);
        let open = |wanted| sessions.iter().any(|session| session.status == wanted);
        let paused = self.is_object_paused(id);
        let state = if self.executor_asks(id) {
            "waiting_for_person"
        } else if open(SessionStatus::Running) {
            "running"
        } else if open(SessionStatus::AwaitingHuman) {
            "waiting_for_person"
        } else if paused {
            "paused"
        } else if self.request_ready(id) {
            "ready"
        } else {
            "waiting_for_request"
        };
        let last_run = sessions.iter().rev().find(|session| session.initiator != SessionInitiator::System && !session.of_meeting()).map(|session| {
            let messages = self.sidebar.chats.get(id).map_or(&[][..], Vec::as_slice);
            let answer = messages.iter().rfind(|message| {
                message.session_id.as_deref() == Some(&session.id) && message.source_id.is_none()
            });
            let files: Vec<_> = answer
                .into_iter()
                .flat_map(|message| &message.widgets)
                .filter_map(|widget| match widget {
                    ChatWidget::Image { path, .. } | ChatWidget::File { path, .. } => {
                        Some(json!({ "path": path, "exists": std::path::Path::new(path).is_file() }))
                    }
                    _ => None,
                })
                .collect();
            let text: String = answer.map(|message| message.text.chars().take(ANSWER_LIMIT).collect()).unwrap_or_default();
            json!({ "status": session.status, "started": session.started, "finished": session.finished, "answer": text, "files": files })
        });
        let name = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .map(|object| object.name.clone());
        json!({
            "process_id": id,
            "name": name,
            "state": state,
            "paused": paused,
            "done_by_department": self.executor_of(id),
            "starts_by_itself": self.run_line(id).is_some_and(|line| line.state != RunState::NoResult),
            "has_result": self.has_result(id),
            "waits_for": self.start_condition(id),
            "last_run": last_run,
        })
    }
}

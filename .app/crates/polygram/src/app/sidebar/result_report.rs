//! «Отметить как результат»: сообщение Процесса становится отчётом и меняет факты показателей.

use std::collections::{BTreeMap, BTreeSet};

use egui::{Margin, RichText};
use polygram_canvas::modal;
use polygram_core::{Command, Direction, EntryIx, MetricKind, MetricValue, NodeKind, Scope};

use serde_json::{json, Value as JsonValue};

use super::result_card::{CardLine, CardState, ResultCard};
use super::{
    model::{AGENT_ROOT_ID, USER_ROOT_ID},
    sessions::{now_label, SessionStatus, ANSWER},
    state::{ChatWidget, MessageRole, SidebarMessage},
    style,
};
use crate::app::acceptance::NO_EVIDENCE;
use crate::app::conversation::Marker;
use crate::app::id::unique_id;
use crate::app::interaction::metric::{parse_metric_value, value_row::render_value_row};
use crate::app::mcp::commands::OUTSIDE;
use crate::app::node_agents::{entry_owner, transferable_widgets};
use crate::app::{persistence, PolygramApp};

mod acceptance;
use acceptance::*;
mod window;
pub(super) use window::*;

pub(crate) const NO_RESULT: &str =
    "В «Результате» процесса нет показателя. Сначала человек указывает, что должно получиться.";

/// Окно значений для одного сообщения. Пустые строки показатели не меняют.
#[derive(Clone, Debug)]
pub struct ResultReport {
    pub process_id: String,
    pub message_index: usize,
    /// Введённое значение по имени показателя.
    pub values: BTreeMap<String, String>,
    pub error: Option<String>,
}

/// Чем человек подтверждает результат в карточке.
pub(crate) enum Proof {
    File(std::path::PathBuf),
    Link(String),
}

/// Исполнитель отметил результатом ответ, который ещё пишет.
#[derive(Clone, Debug)]
pub struct PendingResult {
    session_id: String,
    by: String,
    report: ResultReport,
}

/// Значение показателя вместе с единицей измерения.
pub(crate) fn with_unit(value: &MetricValue, unit: &str) -> String {
    if value.is_null() {
        return "нет значения".to_owned();
    }
    // Процент уже содержит свой знак.
    let text = value.to_string();
    if text.ends_with(unit) {
        text
    } else {
        format!("{text} {unit}")
    }
}

/// Что стало с отмеченным ответом.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Outcome {
    Accepted,
    /// Ждёт, пока человек нажмёт «Принять».
    Waiting,
    /// Не засчитан: подтвердить нечем.
    NoProof,
}

/// Так начинается `event_id` просьбы приложить доказательство.
const PROOF: &str = "proof";
const ASK_PROOF: &str = "Результат не засчитан: в ответе нет доказательства. Приложи готовый файл (путь в обратных кавычках) или ссылку \
    и отметь результат ещё раз. Если приложить нечего, прямо напиши об этом и результат не отмечай.";

struct ResultMetric {
    id: String,
    title: String,
    unit: String,
    ix: EntryIx,
    kind: MetricKind,
    fact: MetricValue,
    goal: MetricValue,
}

impl ResultMetric {
    fn shown(&self, value: &MetricValue) -> String {
        with_unit(value, &self.unit)
    }

    fn adds(&self) -> bool {
        matches!(self.kind, MetricKind::Number | MetricKind::Percentage)
    }

    /// Новый факт: число накапливается, «-1» вычитает, «=5» заменяет. Процент и всё остальное заменяются.
    fn next_fact(&self, input: &str) -> Result<MetricValue, String> {
        let input = input.trim();
        if input.is_empty() {
            return Err("Введите значение".to_owned());
        }
        let (replaces, input) = input
            .strip_prefix('=')
            .map_or((false, input), |rest| (true, rest.trim()));
        let grows = !replaces && (self.kind == MetricKind::Number || input.starts_with(['+', '-']));
        let parsed = if self.adds() {
            let number = input.trim_start_matches('+').replace(',', ".");
            parse_metric_value(&number, self.kind)
        } else {
            parse_metric_value(input, self.kind)
        };
        if parsed.is_null() {
            return Err(format!("Значение не подходит показателю «{}»", self.title));
        }
        if !(grows && self.adds()) {
            return Ok(parsed);
        }
        Ok(match (&self.fact, parsed) {
            (MetricValue::Number(old), MetricValue::Number(add)) => MetricValue::Number(old + add),
            (MetricValue::Percentage(old), MetricValue::Percentage(add)) => {
                MetricValue::Percentage(old + add)
            }
            (_, add) => add,
        })
    }
}

impl PolygramApp {
    /// Без показателя в «Результате» отмечать нечего и работать не над чем.
    pub(crate) fn has_result(&self, process_id: &str) -> bool {
        self.canvas
            .objects
            .iter()
            .any(|object| object.id == process_id && !object.results.is_empty())
    }

    pub(crate) fn open_result_report(&mut self, process_id: &str, message_index: usize) {
        self.sidebar.result_report = Some(ResultReport {
            process_id: process_id.to_owned(),
            message_index,
            values: BTreeMap::new(),
            error: None,
        });
    }

    fn result_metrics(&self, process_id: &str) -> Vec<ResultMetric> {
        let hierarchy = self.engine.hierarchy();
        self.canvas
            .objects
            .iter()
            .find(|object| object.id == process_id)
            .into_iter()
            .flat_map(|object| &object.results)
            .map(|entry| {
                let ix = EntryIx(entry.ix);
                let definition = hierarchy.metric_def(hierarchy.object_metric(ix).metric_def);
                ResultMetric {
                    id: entry.name.clone(),
                    title: entry.title.clone(),
                    unit: definition.unit.clone(),
                    ix,
                    kind: definition.kind,
                    fact: self.engine.values().value[ix.idx()].clone(),
                    goal: self.engine.values().required[ix.idx()].clone(),
                }
            })
            .collect()
    }

    /// Результат отмечает исполнитель, Отдел выше по иерархии, Поли или пользователь.
    pub(crate) fn mark_result(&mut self, params: &JsonValue) -> Result<JsonValue, String> {
        let text = |key: &str| params.get(key).and_then(JsonValue::as_str);
        let process_id = text("object_id").ok_or("Укажите object_id Процесса")?;
        let parent = |id: &str| {
            let objects = &self.canvas.objects;
            objects
                .iter()
                .find(|object| object.id == id)
                .and_then(|object| object.parent.clone())
        };
        if !self
            .canvas
            .objects
            .iter()
            .any(|object| object.id == process_id && object.kind == NodeKind::Process)
        {
            return Err(format!("Процесс не найден: {process_id}"));
        }
        if !self.has_result(process_id) {
            return Err(NO_RESULT.to_owned());
        }
        let source = text("source_id");
        let by = match source {
            None | Some(USER_ROOT_ID) => self.user_shown(),
            Some(AGENT_ROOT_ID) => "Поли".to_owned(),
            Some(OUTSIDE) => "внешний помощник".to_owned(),
            Some(id) => {
                let allowed = std::iter::successors(Some(process_id.to_owned()), |id| parent(id))
                    .take(self.canvas.objects.len() + 1)
                    .any(|above| above == id);
                if !allowed {
                    return Err(
                        "Результат отмечает сам Процесс, Отдел над ним, Поли или пользователь."
                            .to_owned(),
                    );
                }
                let object = self.canvas.objects.iter().find(|object| object.id == id);
                object.map_or_else(|| id.to_owned(), |object| format!("«{}»", object.name))
            }
        };

        let metrics = self.result_metrics(process_id);
        let mut values = BTreeMap::new();
        for item in params
            .get("values")
            .and_then(JsonValue::as_array)
            .into_iter()
            .flatten()
        {
            let entry = item
                .get("entry_id")
                .and_then(JsonValue::as_str)
                .unwrap_or_default();
            let metric = metrics
                .iter()
                .find(|metric| metric.id == entry)
                .ok_or_else(|| format!("В «Результате» Процесса нет показателя {entry}"))?;
            let value = match item.get("value") {
                Some(JsonValue::String(value)) => value.clone(),
                Some(value) if value.is_number() => value.to_string(),
                _ => return Err(format!("Укажите значение показателя {entry}")),
            };
            values.insert(metric.id.clone(), value);
        }
        let marker = match source {
            None | Some(USER_ROOT_ID) => Marker::Person,
            Some(id) if id == process_id => Marker::Worker,
            Some(_) => Marker::Supervisor,
        };
        let mut report = ResultReport {
            process_id: process_id.to_owned(),
            message_index: 0,
            values,
            error: None,
        };
        changes(&metrics, &report).map_err(|error| {
            let known: Vec<_> = metrics
                .iter()
                .map(|metric| format!("{} «{}»", metric.id, metric.title))
                .collect();
            format!("{error}. Показатели Результата: {}", known.join(", "))
        })?;

        let session = text("source_session").filter(|id| !id.is_empty());
        // Отдел сдаёт Процесс, который выполняет сам: результатом станет ответ, который он сейчас пишет.
        let handed = source.and_then(|source| {
            let id = session
                .map(str::to_owned)
                .or_else(|| self.sidebar.running_request_session(source))?;
            let session = self
                .sidebar
                .session(source, &id)
                .filter(|session| session.status.is_open())?;
            session
                .own_work()
                .filter(|link| link.target_id == process_id)
                .map(|link| link.session_id.clone())
        });
        if let Some(session_id) = &handed {
            self.sidebar.reopen_session(process_id, session_id);
        }
        let by_worker = handed.is_some() || source == Some(process_id);
        let own = session.filter(|id| {
            source == Some(process_id) && self.sidebar.session(process_id, id).is_some()
        });
        if let Some(session_id) = handed
            .or_else(|| own.map(str::to_owned))
            .or_else(|| self.sidebar.running_request_session(process_id))
        {
            if source.is_none() {
                return Err(
                    "Процесс сейчас отвечает. Укажите source_id того, кто отмечает результат."
                        .to_owned(),
                );
            }
            if by_worker {
                self.sidebar
                    .pending_results
                    .retain(|pending| pending.session_id != session_id);
                self.sidebar.pending_results.push(PendingResult {
                    session_id,
                    by,
                    report,
                });
                return Ok(json!({
                    "object_id": process_id,
                    "marked": false,
                    "pending": true,
                    "message": "Ответ этого запуска станет результатом, когда придёт в чат. В нём должна быть ссылка или путь к готовому файлу в обратных кавычках.",
                }));
            }
        }
        report.message_index = self
            .returned_answer(source, session, process_id)
            .or_else(|| self.last_answer(process_id, None))
            .ok_or("В чате Процесса нет ответа, который можно отметить результатом")?;
        let outcome = self.apply_result_report(&report, Some(&by), marker)?;
        let message = match outcome {
            Outcome::Accepted => "Результат принят, показатели изменились.",
            Outcome::Waiting => "Результат сдан и ждёт, пока человек нажмёт «Принять» в чате Процесса. До этого показатели не меняются. Второй раз не отмечай.",
            Outcome::NoProof => NO_EVIDENCE,
        };
        Ok(
            json!({ "object_id": process_id, "marked": outcome == Outcome::Accepted, "pending": outcome != Outcome::Accepted, "message": message }),
        )
    }

    /// Отдел отмечает тот ответ, который вернулся в его сессию, а не самый свежий в чате Процесса.
    fn returned_answer(
        &self,
        source: Option<&str>,
        session: Option<&str>,
        process_id: &str,
    ) -> Option<usize> {
        let received = self.sidebar.chats.get(source?)?.iter().rfind(|message| {
            message.source_id.as_deref() == Some(process_id)
                && message.session_id.as_deref() == session
                && message
                    .event_id
                    .as_deref()
                    .is_some_and(|id| id.starts_with(ANSWER))
        })?;
        let original = received.event_id.as_deref()?.strip_prefix(ANSWER)?;
        let messages = self.sidebar.chats.get(process_id)?;
        messages
            .iter()
            .rposition(|message| message.event_id.as_deref() == Some(original))
    }

    /// Последний ответ исполнителя; ответ, закончившийся ошибкой, результатом не бывает.
    fn last_answer(&self, process_id: &str, session_id: Option<&str>) -> Option<usize> {
        let person = self.sidebar.node_entity(process_id).is_person();
        let messages = self.sidebar.chats.get(process_id)?;
        messages.iter().rposition(|message| {
            message.source_id.is_none()
                && (person || message.role == MessageRole::Agent)
                && session_id.is_none_or(|id| message.session_id.as_deref() == Some(id))
                && message.session_id.as_deref().is_none_or(|id| {
                    let session = self.sidebar.session(process_id, id);
                    session.is_none_or(|session| session.status != SessionStatus::Error)
                })
        })
    }

    /// Чем закончил Процесс: последний отмеченный ответ, а без отметки — просто последний.
    pub(crate) fn last_result(&self, process_id: &str) -> Option<&SidebarMessage> {
        let messages = self.sidebar.chats.get(process_id)?;
        let marked = messages.iter().rfind(|message| {
            message.source_id.is_none()
                && message.widgets.iter().any(|widget| {
                    matches!(widget, ChatWidget::Status { text } if text.starts_with("Отмечено результатом") || text.starts_with("Результат · "))
                })
        });
        marked.or_else(|| messages.get(self.last_answer(process_id, None)?))
    }

    /// Ответы, которые исполнитель отметил во время работы, пришли в чат.
    pub(crate) fn tick_results(&mut self) {
        for mut pending in std::mem::take(&mut self.sidebar.pending_results) {
            let process_id = pending.report.process_id.clone();
            let Some(session) = self.sidebar.session(&process_id, &pending.session_id) else {
                continue;
            };
            if session.status.is_open() {
                self.sidebar.pending_results.push(pending);
            } else if let Some(index) = self.last_answer(&process_id, Some(&pending.session_id)) {
                pending.report.message_index = index;
                // Значения уже проверены; Процесс или показатель могли удалить во время работы.
                match self.apply_result_report(&pending.report, Some(&pending.by), Marker::Worker) {
                    Ok(Outcome::NoProof) => self.ask_for_proof(&process_id, &pending.session_id),
                    Ok(_) => {}
                    Err(error) => {
                        let text = format!("Результат не отмечен: {error}");
                        self.sidebar.append_to_session(
                            &process_id,
                            &pending.session_id,
                            text,
                            unique_id("result-error"),
                            Vec::new(),
                        );
                    }
                }
            }
        }
    }

    /// Просит агента приложить доказательство один раз за работу: дальше решает человек.
    fn ask_for_proof(&mut self, process_id: &str, session_id: &str) {
        if self.write_proof_question(process_id, session_id) {
            // Ошибка запуска видна в этой же сессии.
            let _ = self.queue_node_agent_reply(process_id, 1);
            persistence::save_now(self);
        }
    }

    fn write_proof_question(&mut self, process_id: &str, session_id: &str) -> bool {
        let asked = self
            .sidebar
            .chats
            .get(process_id)
            .into_iter()
            .flatten()
            .any(|message| {
                message.session_id.as_deref() == Some(session_id)
                    && message
                        .event_id
                        .as_deref()
                        .is_some_and(|id| id.starts_with(PROOF))
            });
        if asked
            || self.sidebar.node_entity(process_id).is_person()
            || self.is_object_paused(process_id)
        {
            return false;
        }
        self.sidebar.ask_in_session(
            process_id,
            session_id,
            AGENT_ROOT_ID,
            ASK_PROOF.to_owned(),
            unique_id(PROOF),
        );
        self.sidebar.reopen_session(process_id, session_id);
        true
    }

    fn result_message(&mut self, process_id: &str, index: usize) -> Option<&mut SidebarMessage> {
        self.sidebar.chats.get_mut(process_id)?.get_mut(index)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::test_support::{run_ui, test_app, viewport_input};
    use polygram_core::NodeKind;

    pub(crate) fn app_with_consumer(name: &str) -> (PolygramApp, std::path::PathBuf) {
        let (mut app, directory) = test_app(name);
        let object = |id: &str, x: i32| Command::AddObject {
            id: Some(id.to_owned()),
            name: format!("Процесс {id}"),
            kind: NodeKind::Process,
            author: None,
            at: Some([x, 10]),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        };
        let metric = |object: &str, dir, value| Command::AddMetricEntry {
            object: object.to_owned(),
            dir,
            id: Some("лиды".to_owned()),
            metric_def: "leads".to_owned(),
            name: "Лиды".to_owned(),
            value,
            required: MetricValue::Null,
            max: None,
            fact: MetricValue::Null,
        };
        app.apply_batch(vec![
            object("205", 10),
            object("206", 100),
            object("207", 200),
            Command::AddMetricDef {
                id: Some("leads".to_owned()),
                name: "Лиды".to_owned(),
                kind: MetricKind::Number,
                unit: String::new(),
                api: None,
            },
            metric("205", Direction::Result, MetricValue::Number(3.0)),
            metric("206", Direction::Request, MetricValue::Null),
            Command::Connect {
                from_object: "205".to_owned(),
                from_entry: "лиды".to_owned(),
                to_object: "206".to_owned(),
                to_entry: "лиды".to_owned(),
                throughput: 100.0,
            },
        ]);
        app.apply_batch(vec![
            Command::AddMetricDef {
                id: Some("revenue".to_owned()),
                name: "Выручка".to_owned(),
                kind: MetricKind::Number,
                unit: "$".to_owned(),
                api: None,
            },
            Command::AddMetricEntry {
                object: "205".to_owned(),
                dir: Direction::Result,
                id: Some("выручка".to_owned()),
                metric_def: "revenue".to_owned(),
                name: "Выручка".to_owned(),
                value: MetricValue::Number(100.0),
                required: MetricValue::Null,
                max: None,
                fact: MetricValue::Null,
            },
        ]);
        app.sidebar.append_message_once(
            "205",
            super::super::state::MessageRole::Agent,
            "Нашлись два клиента".to_owned(),
            "found".to_owned(),
        );
        (app, directory)
    }

    #[test]
    fn marked_message_changes_facts_and_is_visible_to_the_consumer() {
        let (mut app, directory) = app_with_consumer("result_report");
        app.open_result_report("205", 0);
        let mut report = app.sidebar.result_report.clone().expect("window is open");
        let set = |report: &mut ResultReport, leads: &str, revenue: &str| {
            report.values.insert("лиды".to_owned(), leads.to_owned());
            report
                .values
                .insert("выручка".to_owned(), revenue.to_owned());
        };
        let facts = |app: &PolygramApp| {
            let metrics = app.result_metrics("205");
            metrics
                .into_iter()
                .map(|metric| metric.fact)
                .collect::<Vec<_>>()
        };

        assert!(app
            .apply_result_report(&report, None, Marker::Person)
            .is_err());
        // Ошибка во второй строке не даёт измениться и первой.
        set(&mut report, "+2", "много");
        assert!(app
            .apply_result_report(&report, None, Marker::Person)
            .is_err());
        assert_eq!(
            facts(&app),
            [MetricValue::Number(3.0), MetricValue::Number(100.0)]
        );
        assert!(!app.sidebar.chats.contains_key("206"));

        set(&mut report, "2", "=250");
        // Без доказательства не засчитывается и отметка человека: карточка просит его приложить.
        assert_eq!(
            app.apply_result_report(&report, None, Marker::Person),
            Ok(Outcome::NoProof)
        );
        assert_eq!(
            facts(&app),
            [MetricValue::Number(3.0), MetricValue::Number(100.0)]
        );
        assert_eq!(app.sidebar.open_cards("205").count(), 1);
        app.attach_proof(
            "205",
            0,
            Proof::Link("https://polygram.id/leads".to_owned()),
        )
        .expect("attach proof");
        assert_eq!(app.sidebar.open_cards("205").count(), 0);
        assert_eq!(
            facts(&app),
            [MetricValue::Number(5.0), MetricValue::Number(250.0)]
        );
        let status = |widgets: &[ChatWidget], change: &str| {
            widgets.iter().any(
                |widget| matches!(widget, ChatWidget::Status { text } if text.contains(change)),
            )
        };
        assert!(status(&app.sidebar.chats["205"][0].widgets, "3 → 5"));
        assert!(status(
            &app.sidebar.chats["205"][0].widgets,
            "100 $ → 250 $"
        ));
        let received = &app.sidebar.chats["206"][0];
        assert_eq!(
            received.text,
            "Нашлись два клиента\n\nПриложено: https://polygram.id/leads"
        );
        assert!(
            received.result.is_none(),
            "карточка остаётся у того, кто сдал"
        );
        assert_eq!(received.source_id.as_deref(), Some("205"));
        assert!(status(&received.widgets, "3 → 5"));
        assert!(!status(&received.widgets, "Выручка"));
        assert!(!app.sidebar.chats.contains_key("207"));
        assert!(!app.voice.text_target_active("206"));

        // Пустая строка оставляет показатель прежним.
        set(&mut report, "=4", " ");
        app.apply_result_report(&report, None, Marker::Person)
            .expect("replace fact");
        assert_eq!(
            facts(&app),
            [MetricValue::Number(4.0), MetricValue::Number(250.0)]
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove report directory");
    }

    #[test]
    fn executor_and_managers_mark_the_result_in_the_chat_of_the_process() {
        let (mut app, directory) = app_with_consumer("result_report_agents");
        app.apply_batch(vec![Command::AddObject {
            id: Some("300".to_owned()),
            name: "Отдел".to_owned(),
            kind: NodeKind::Department,
            author: None,
            at: Some([400, 10]),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        }]);
        let mark = |app: &mut PolygramApp, source: &str, value: &str| {
            app.mark_result(&json!({
                "object_id": "205",
                "source_id": source,
                "values": [{"entry_id": "лиды", "value": value}],
            }))
        };
        let fact = |app: &PolygramApp| app.result_metrics("205")[0].fact.clone();
        app.sidebar.set_node_config(
            "205",
            crate::app::sidebar::state::NodeAgentConfig {
                entity: crate::app::sidebar::state::NodeEntityKind::Agent,
                ..Default::default()
            },
        );
        // Чужой Процесс и чужой Отдел результат не отмечают.
        assert!(mark(&mut app, "206", "+1").is_err());
        assert!(mark(&mut app, "300", "+1").is_err());
        let error = app.mark_result(&json!({"object_id": "205"})).unwrap_err();
        assert!(error.contains("лиды"), "{error}");
        let refused = mark(&mut app, "agent-poly", "+1").unwrap_err();
        assert!(refused.contains("Нет доказательства"), "{refused}");
        assert_eq!(fact(&app), MetricValue::Number(3.0));
        app.sidebar.chats.get_mut("205").unwrap()[0]
            .text
            .push_str(": https://polygram.id/leads");
        let user = app.user_shown();
        assert_eq!(mark(&mut app, "agent-poly", "+1").unwrap()["pending"], true);
        assert_eq!(
            fact(&app),
            MetricValue::Number(3.0),
            "без автопилота результат ждёт человека"
        );
        assert!(app.sidebar.waits_for_me("205"));
        let card = app.sidebar.chats["205"].len() - 1;
        app.accept_result("205", card, &user).unwrap();
        assert!(
            app.accept_result("205", card, &user).is_err(),
            "второй раз не принимается"
        );
        assert!(mark(&mut app, "agent-poly", "+1")
            .unwrap_err()
            .contains("уже принят"));
        assert_eq!(fact(&app), MetricValue::Number(4.0));
        let marked = app.sidebar.chats["205"].last().unwrap();
        assert!(marked.widgets.contains(&ChatWidget::Status {
            text: format!("Отмечено результатом: сдал Поли, принял {user} · доказательство: https://polygram.id/leads")
        }));

        // Свой ответ исполнитель отмечает до конца работы, поэтому отметка ждёт ответа.
        app.sidebar.append_message_once(
            "205",
            MessageRole::User,
            "Ещё".to_owned(),
            "more".to_owned(),
        );
        let session = app.sidebar.session_of_event("205", "more").unwrap();
        app.sidebar.bind_cycle("205", &session, "cycle");
        assert_eq!(mark(&mut app, "205", "+5").unwrap()["pending"], true);
        app.tick_results();
        assert_eq!(fact(&app), MetricValue::Number(4.0));
        app.sidebar.close_cycle("205", &session, "cycle");
        app.sidebar.complete_session(
            "205",
            &session,
            "Готово: https://polygram.id/done".to_owned(),
            "done".to_owned(),
            Vec::new(),
            SessionStatus::Done,
        );
        app.tick_results();
        app.tick_results();
        assert_eq!(fact(&app), MetricValue::Number(4.0));
        // Пока работа ждала, число изменилось: сданное прибавляется к нынешнему.
        app.apply_cmd(Command::SetValue {
            object: "205".to_owned(),
            entry: "лиды".to_owned(),
            value: MetricValue::Number(5.0),
        });
        // Включённый автопилот принимает и то, что уже ждало.
        app.set_autopilot("agent-poly", true);
        assert_eq!(fact(&app), MetricValue::Number(10.0));
        let marked = app.sidebar.chats["205"].last().unwrap();
        assert!(marked.text.starts_with("Готово"));
        let status = |app: &PolygramApp| match &app.sidebar.chats["205"].last().unwrap().widgets[0]
        {
            ChatWidget::Status { text } => text.clone(),
            other => panic!("{other:?}"),
        };
        assert!(status(&app).contains("принял Поли на автопилоте"));
        let origin = app.history.origin("205", "лиды").unwrap();
        assert_eq!(
            (origin.who.as_str(), origin.basis.as_str()),
            ("«Процесс 205»", "https://polygram.id/done")
        );

        // Поли на автопилоте принимает работу сама, Отдел на автопилоте ближе и принимает раньше неё.
        assert_eq!(
            app.accepts_alone("205").as_deref(),
            Some("Поли на автопилоте")
        );
        app.apply_cmd(Command::SetObjectParent {
            object: "205".to_owned(),
            parent: Some("300".to_owned()),
        });
        let mut config = app.sidebar.node_config("300");
        (config.claude.enabled, config.claude.autopilot) = (true, true);
        app.sidebar.set_node_config("300", config);
        assert_eq!(
            app.accepts_alone("205").as_deref(),
            Some("Отдел «Отдел» на автопилоте")
        );
        // Отдел видит число своего Процесса вместе с тем, кто, когда и на чём его основал.
        let department = crate::app::sidebar::model::SidebarTarget {
            id: "300".to_owned(),
            kind: crate::app::sidebar::model::SidebarTargetKind::Department,
            name: "Отдел".to_owned(),
            description: String::new(),
            icon: egui_lucide::Lucide::Bot,
            has_result: false,
        };
        let state = app.node_state(&department, None);
        assert!(
            state.contains("доказательство: https://polygram.id/done"),
            "{state}"
        );
        assert!(state.contains("источник и дата неизвестны"), "{state}");
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove result report directory");
    }

    #[test]
    fn returned_work_keeps_the_number_and_missing_proof_is_asked_once() {
        let (mut app, directory) = app_with_consumer("result_card_return");
        app.sidebar.append_message_once(
            "205",
            MessageRole::User,
            "Найди клиентов".to_owned(),
            "ask".to_owned(),
        );
        let session = app.sidebar.session_of_event("205", "ask").unwrap();
        let answer = |app: &mut PolygramApp, text: &str, event: &str| {
            app.sidebar.append_to_session(
                "205",
                &session,
                text.to_owned(),
                event.to_owned(),
                Vec::new(),
            );
            app.sidebar.chats["205"].len() - 1
        };
        let report = |message_index| ResultReport {
            process_id: "205".to_owned(),
            message_index,
            values: BTreeMap::from([("лиды".to_owned(), "+2".to_owned())]),
            error: None,
        };
        let first = answer(&mut app, "Нашёл двоих", "one");
        assert_eq!(
            app.apply_result_report(&report(first), Some("«Процесс 205»"), Marker::Worker),
            Ok(Outcome::NoProof)
        );
        assert!(
            !app.write_proof_question("205", &session),
            "людям программа не напоминает"
        );
        let config = crate::app::sidebar::state::NodeAgentConfig {
            entity: crate::app::sidebar::state::NodeEntityKind::Agent,
            ..Default::default()
        };
        app.sidebar.set_node_config("205", config);
        assert!(app.write_proof_question("205", &session));
        assert!(!app.write_proof_question("205", &session));
        let asked = app.sidebar.chats["205"]
            .iter()
            .filter(|message| message.text == ASK_PROOF)
            .count();
        assert_eq!(asked, 1);
        // Новая сдача той же работы заменяет прежнюю карточку.
        let second = answer(&mut app, "Нашёл двоих: https://polygram.id/two", "two");
        assert_eq!(
            app.apply_result_report(&report(second), Some("«Процесс 205»"), Marker::Worker),
            Ok(Outcome::Waiting)
        );
        assert!(app.sidebar.chats["205"][first].result.is_none());
        app.return_result("205", second).unwrap();
        let user = app.user_shown();
        assert!(app.accept_result("205", second, &user).is_err());
        assert_eq!(app.result_metrics("205")[0].fact, MetricValue::Number(3.0));
        assert!(app.sidebar.focus_composer);
        assert_eq!(app.sidebar.open_cards("205").count(), 0);
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove result card directory");
    }

    #[test]
    fn window_lists_every_result_metric() {
        let (mut app, directory) = app_with_consumer("result_report_window");
        app.open_result_report("205", 0);
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut shown = String::new();
        for _ in 0..3 {
            let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            let output = run_ui(&context, input, |ctx| render(&mut app, ctx));
            shown = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(format!("{}\n", text.galley.text())),
                    _ => None,
                })
                .collect();
        }
        for text in ["Лиды", "3", "Выручка", "100", "$"] {
            assert!(shown.lines().any(|line| line == text), "{text}: {shown}");
        }
        assert!(app.sidebar.result_report.is_some());
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove report directory");
    }
}

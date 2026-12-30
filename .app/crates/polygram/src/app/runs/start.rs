//! Когда Процесс начинает работу и что он при этом получает.

use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

use polygram_core::{
    types::local_clock, Command, EntryIx, MetricValue, NodeKind, Scope, StatusCode,
};

use super::Seen;
use crate::app::{
    id::unique_id,
    node_agents::{entry_owner, transferable_widgets},
    sidebar::{
        result_report::{with_unit, NO_RESULT},
        sessions::SessionLink,
        state::ChatWidget,
    },
    PolygramApp,
};

const HOUR: Duration = Duration::from_secs(3600);
/// Больше запусков в час без «Повтора» бывает только у процессов, которые запускают друг друга.
const MAX_RUNS_PER_HOUR: usize = 20;
/// Сколько знаков прошлого шага получает следующий.
const PREVIOUS_LIMIT: usize = 4_000;

/// Стало ли условие другим: удовлетворился показатель или изменилось его значение.
/// Новый показатель сам по себе работу не начинает.
fn became_ready(before: &Seen, now: &Seen) -> bool {
    now.values().all(Option::is_some)
        && now
            .iter()
            .any(|(entry, value)| before.get(entry).is_some_and(|old| old != value))
}

impl PolygramApp {
    pub(super) fn requests(&self, process_id: &str) -> Vec<EntryIx> {
        let process = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == process_id);
        process
            .into_iter()
            .flat_map(|object| &object.requests)
            .map(|entry| EntryIx(entry.ix))
            .collect()
    }

    pub(super) fn request_ready(&self, process_id: &str) -> bool {
        let requests = self.requests(process_id);
        !requests.is_empty()
            && requests
                .iter()
                .all(|entry| self.engine.values().status[entry.idx()] == StatusCode::Ok)
    }

    fn seen_now(&self, process_id: &str) -> Seen {
        let (hierarchy, values) = (self.engine.hierarchy(), self.engine.values());
        let from_service: BTreeSet<(&str, &str)> = self
            .sources
            .registry()
            .sources()
            .iter()
            .flat_map(|source| &source.metrics)
            .flat_map(|metric| &metric.bindings)
            .map(|binding| (binding.object.as_str(), binding.entry.as_str()))
            .collect();
        self.requests(process_id)
            .into_iter()
            .map(|entry| {
                // Число из сервиса меняется при каждом обновлении: важно только, удовлетворён ли Запрос.
                let own = hierarchy.object_metric(entry).ext_id.as_str();
                let outside = from_service.contains(&(process_id, own))
                    || hierarchy.in_entries(entry).any(|edge| {
                        let from = hierarchy.edge(edge).from;
                        let owner = entry_owner(hierarchy, from);
                        from_service.contains(&(
                            owner.as_str(),
                            hierarchy.object_metric(from).ext_id.as_str(),
                        ))
                    });
                let value = if outside {
                    String::new()
                } else {
                    values.value[entry.idx()].to_string()
                };
                let ready = values.status[entry.idx()] == StatusCode::Ok;
                (
                    hierarchy.object_metric(entry).ext_id.clone(),
                    ready.then_some(value),
                )
            })
            .collect()
    }

    /// `true` — что-то изменилось и карту нужно сохранить.
    pub(super) fn start_ready_processes(&mut self) -> bool {
        let processes: Vec<String> = self
            .canvas
            .objects
            .iter()
            .filter(|object| object.kind == NodeKind::Process && !object.requests.is_empty())
            .map(|object| object.id.clone())
            .collect();
        let mut changed = false;
        for process_id in processes {
            let now = self.seen_now(&process_id);
            let before = self.runs.data.seen.get(&process_id);
            if before == Some(&now) {
                continue;
            }
            if before.is_some_and(|before| became_ready(before, &now)) {
                if self.runs_by_agent(&process_id) {
                    // Начнёт сам, как только человек укажет Результат.
                    if !self.has_result(&process_id) {
                        continue;
                    }
                    // Изменение не теряется: работа начнётся после паузы или после идущей работы.
                    if self.is_object_paused(&process_id)
                        || self.sidebar.running_start(&process_id).is_some()
                        || self.executor_is_busy(&process_id)
                    {
                        continue;
                    }
                    if self.too_many_runs(&process_id) {
                        self.runs.data.paused.insert(process_id.clone());
                        self.append_agent_chat(
                            &process_id,
                            format!(
                                "Процесс на паузе: за час он начался уже {MAX_RUNS_PER_HOUR} раз. \
                                 Возможно, процессы запускают друг друга по кругу. Проверь связи и нажми «Продолжить».",
                            ),
                            "too-many-runs",
                            Vec::new(),
                        );
                        self.runs.data.seen.insert(process_id, now);
                        changed = true;
                        continue;
                    }
                    if let Err(error) = self.start_process(&process_id) {
                        self.append_agent_chat(
                            &process_id,
                            format!("Работа не началась: {error}"),
                            "start-error",
                            Vec::new(),
                        );
                        self.runs.data.seen.insert(process_id, now);
                    }
                    changed = true;
                    continue;
                }
            }
            self.runs.data.seen.insert(process_id, now);
            changed = true;
        }
        changed
    }

    fn too_many_runs(&mut self, process_id: &str) -> bool {
        let scheduled = self.requests(process_id).iter().any(|entry| {
            matches!(
                self.engine.values().required[entry.idx()],
                MetricValue::Repeat(_)
            )
        });
        if scheduled {
            return false;
        }
        let recent = self.runs.recent.entry(process_id.to_owned()).or_default();
        while recent.front().is_some_and(|start| start.elapsed() > HOUR) {
            recent.pop_front();
        }
        if recent.len() >= MAX_RUNS_PER_HOUR {
            recent.clear();
            return true;
        }
        recent.push_back(Instant::now());
        false
    }

    /// Начинает работу Процесса в чистой сессии.
    pub(super) fn start_process(&mut self, process_id: &str) -> Result<(), String> {
        if !self.runs_by_agent(process_id) {
            return Err("Этот процесс выполняет человек, а не агент.".to_owned());
        }
        if !self.has_result(process_id) {
            return Err(NO_RESULT.to_owned());
        }
        if self.sidebar.running_start(process_id).is_some() {
            return Err("Процесс уже работает.".to_owned());
        }
        if self.executor_is_busy(process_id) {
            return Err(
                "Отдел сейчас выполняет другой процесс. Дождитесь, когда он закончит.".to_owned(),
            );
        }
        let ready = self.request_ready(process_id);
        // Наступившее время израсходовано: следующий запуск — в следующий раз.
        let now = local_clock(chrono::Utc::now());
        let next: Vec<Command> = self
            .requests(process_id)
            .into_iter()
            .filter_map(|entry| match self.engine.values().required[entry.idx()] {
                MetricValue::Repeat(mut repeat) if repeat.next <= now => {
                    repeat.next = repeat.following(now);
                    Some(Command::SetRequired {
                        object: process_id.to_owned(),
                        entry: self.engine.hierarchy().object_metric(entry).ext_id.clone(),
                        required: MetricValue::Repeat(repeat),
                    })
                }
                _ => None,
            })
            .collect();
        let (text, widgets, source) = self.start_words(process_id, ready);
        if !next.is_empty() {
            self.record_user();
            let applied = self.engine.apply_batch(Scope::Root, next);
            // Следующий срок повтора — ход времени, а не чья-то правка.
            self.history.skip_to(self.engine.command_journal().len());
            self.sync_canvas_from_engine();
            applied.map_err(|(_, error)| error.to_string())?;
        }
        let seen = self.seen_now(process_id);
        self.runs.data.seen.insert(process_id.to_owned(), seen);
        self.sidebar.append_start(
            process_id,
            text,
            unique_id(&format!("start-{process_id}")),
            widgets,
            source,
        );
        // Ошибка запуска уже видна в этой сессии; повторяет работу человек.
        let _ = self.queue_node_agent_reply(process_id, 0);
        Ok(())
    }

    /// Процессы, чьи Результаты питают Запрос этого Процесса.
    pub(crate) fn producers(&self, process_id: &str) -> Vec<String> {
        let hierarchy = self.engine.hierarchy();
        let mut producers = Vec::new();
        for entry in self.requests(process_id) {
            for edge in hierarchy.in_entries(entry) {
                let owner = entry_owner(hierarchy, hierarchy.edge(edge).from);
                if owner != process_id && !producers.contains(&owner) {
                    producers.push(owner);
                }
            }
        }
        producers
    }

    /// Начать пора, но Отдел занят другим своим Процессом.
    pub(super) fn waits_for_executor(&self, process_id: &str) -> bool {
        self.executor_is_busy(process_id)
            && self
                .runs
                .data
                .seen
                .get(process_id)
                .is_some_and(|before| became_ready(before, &self.seen_now(process_id)))
    }

    /// Задание: значения Запроса с единицами и последние результаты процессов, которые его питают.
    fn start_words(
        &self,
        process_id: &str,
        ready: bool,
    ) -> (String, Vec<ChatWidget>, Option<SessionLink>) {
        let (hierarchy, values) = (self.engine.hierarchy(), self.engine.values());
        let title = |id: &str| {
            self.canvas
                .objects
                .iter()
                .find(|object| object.id == id)
                .map_or_else(|| id.to_owned(), |object| object.name.clone())
        };
        let mut text = if ready {
            "Запрос готов, начинай работу."
        } else {
            "Человек запустил работу."
        }
        .to_owned();
        let process = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == process_id);
        for entry in process.into_iter().flat_map(|object| &object.requests) {
            let ix = EntryIx(entry.ix);
            let unit = &hierarchy
                .metric_def(hierarchy.object_metric(ix).metric_def)
                .unit;
            let (value, required) = (&values.value[ix.idx()], &values.required[ix.idx()]);
            let shown = match (value.is_null(), required.is_null()) {
                (true, _) => with_unit(required, unit),
                (false, true) => with_unit(value, unit),
                (false, false) => format!(
                    "{} (нужно {})",
                    with_unit(value, unit),
                    with_unit(required, unit)
                ),
            };
            text.push_str(&format!("\n- {}: {}", entry.title, shown.trim()));
        }
        let (mut widgets, mut source) = (Vec::new(), None);
        for producer in self.producers(process_id) {
            let Some(message) = self.last_result(&producer) else {
                continue;
            };
            let mut words: String = message.text.chars().take(PREVIOUS_LIMIT).collect();
            if words.len() < message.text.len() {
                words.push('…');
            }
            text.push_str(&format!("\n\nРезультат «{}»:\n{words}", title(&producer)));
            let files = transferable_widgets(message.widgets.clone()).into_iter();
            widgets.extend(files.filter(|widget| !matches!(widget, ChatWidget::Status { .. })));
            if source.is_none() {
                source = message.session_id.clone().map(|session_id| SessionLink {
                    target_id: producer.clone(),
                    session_id,
                });
            }
        }
        text.push_str("\n\nКогда закончишь, отметь результат и запиши, сколько сделано по каждому показателю Результата. Приложи файл или ссылку: без них результат не засчитывается.");
        (text, widgets, source)
    }
}

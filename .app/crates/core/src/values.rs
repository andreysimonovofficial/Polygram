//! Хранилище Фактов, Планов и статусов записей контейнеров.

use crate::{hierarchy::Hierarchy, types::*};
use chrono::{DateTime, Utc};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Values {
    /// Факт записи. У Запроса вычисляется по входящим Результатам.
    pub value: Vec<MetricValue>,
    /// Совместимое представление Факта Запроса для существующих представлений.
    pub supplied: Vec<MetricValue>,
    /// Число, которое Запросу прислал сервис. Действует, пока у Запроса нет связи на карте.
    pub given: Vec<MetricValue>,
    /// План записи. У Результата вычисляется по исходящим Запросам целей.
    pub required: Vec<MetricValue>,
    pub max: Vec<Option<MetricValue>>,
    /// Legacy-зеркало `value`; независимого второго Факта больше нет.
    pub fact: Vec<MetricValue>,
    pub status: Vec<StatusCode>,
    pub dirty_out: Vec<bool>,
    pub dirty_in: Vec<bool>,
    pub out_list: Vec<EntryIx>,
    pub in_list: Vec<EntryIx>,
    pub alloc: Vec<f64>,
}

impl Values {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ensure(&mut self, object_metrics: usize, edges: usize) {
        if self.value.len() < object_metrics {
            let old = self.value.len();
            self.value.resize(object_metrics, MetricValue::Null);
            self.supplied.resize(object_metrics, MetricValue::Null);
            self.given.resize(object_metrics, MetricValue::Null);
            self.required.resize(object_metrics, MetricValue::Null);
            self.max.resize(object_metrics, None);
            self.fact.resize(object_metrics, MetricValue::Null);
            self.status.resize(object_metrics, StatusCode::Ok);
            self.dirty_out.resize(object_metrics, false);
            self.dirty_in.resize(object_metrics, false);
            for i in old..object_metrics {
                self.out_list.push(EntryIx(i as u32));
                self.in_list.push(EntryIx(i as u32));
            }
        }
        if self.alloc.len() < edges {
            self.alloc.resize(edges, 0.0);
        }
    }

    pub fn reset_metric(&mut self, e: EntryIx) {
        let i = e.idx();
        self.value[i] = MetricValue::Null;
        self.supplied[i] = MetricValue::Null;
        self.given[i] = MetricValue::Null;
        self.required[i] = MetricValue::Null;
        self.max[i] = None;
        self.fact[i] = MetricValue::Null;
        self.status[i] = StatusCode::Ok;
    }

    /// Переводит всё записанное в новый тип показателя.
    pub(crate) fn convert(&mut self, e: EntryIx, kind: MetricKind) {
        let i = e.idx();
        for value in [
            &mut self.value[i],
            &mut self.required[i],
            &mut self.fact[i],
            &mut self.given[i],
            &mut self.supplied[i],
        ] {
            *value = value.converted(kind);
        }
        self.max[i] = self.max[i]
            .take()
            .map(|max| max.converted(kind))
            .filter(|max| !max.is_null());
    }

    pub fn mark_out(&mut self, e: EntryIx) {
        self.dirty_out[e.idx()] = true;
        self.out_list.push(e);
    }

    pub fn mark_in(&mut self, e: EntryIx) {
        self.dirty_in[e.idx()] = true;
        self.in_list.push(e);
    }

    pub fn mark_metric(&mut self, h: &Hierarchy, e: EntryIx) {
        let meta = h.object_metric(e);
        match meta.direction {
            Direction::Result => self.mark_out(e),
            Direction::Request => self.mark_in(e),
        }
    }

    pub fn mark_sources_of(&mut self, h: &Hierarchy, request_entry: EntryIx) {
        for edge in h.in_entries(request_entry) {
            let from = h.edge(edge).from;
            self.mark_out(from);
        }
    }

    pub fn recompute_all(
        &mut self,
        h: &Hierarchy,
        changes: &mut Vec<(EntryIx, StatusCode, StatusCode)>,
    ) {
        changes.clear();
        for e in h.live_object_metrics() {
            let meta = h.object_metric(e);
            if meta.direction == Direction::Result {
                self.recompute_exit(h, e, changes);
            }
        }
        for e in h.live_object_metrics() {
            let meta = h.object_metric(e);
            if meta.direction == Direction::Request {
                self.recompute_request(h, e, changes);
            }
        }
    }

    pub fn settle(&mut self, h: &Hierarchy, changes: &mut Vec<(EntryIx, StatusCode, StatusCode)>) {
        changes.clear();
        let out_list: Vec<EntryIx> = self.out_list.drain(..).collect();
        for &e in &out_list {
            if self.dirty_out[e.idx()] {
                self.dirty_out[e.idx()] = false;
                self.recompute_exit(h, e, changes);
            }
        }
        let in_list: Vec<EntryIx> = self.in_list.drain(..).collect();
        for &e in &in_list {
            if self.dirty_in[e.idx()] {
                self.dirty_in[e.idx()] = false;
                self.recompute_request(h, e, changes);
            }
        }
    }

    fn metric_kind(&self, h: &Hierarchy, e: EntryIx) -> MetricKind {
        let meta = h.object_metric(e);
        h.metric_def(meta.metric_def).kind
    }

    fn set_status(
        &mut self,
        e: EntryIx,
        new_status: StatusCode,
        changes: &mut Vec<(EntryIx, StatusCode, StatusCode)>,
    ) {
        let i = e.idx();
        if new_status != self.status[i] {
            let old = self.status[i];
            self.status[i] = new_status;
            changes.push((e, old, new_status));
        }
    }

    fn recompute_exit(
        &mut self,
        h: &Hierarchy,
        e: EntryIx,
        changes: &mut Vec<(EntryIx, StatusCode, StatusCode)>,
    ) {
        let meta = h.object_metric(e);
        debug_assert_eq!(meta.direction, Direction::Result);
        let i = e.idx();
        let kind = self.metric_kind(h, e);
        self.fact[i] = self.value[i].clone();

        // Отсутствие целей — безвыходное накопление, всегда «В избытке».
        if !h.has_edges(e) {
            self.required[i] = if is_numeric(kind) {
                numeric_value(kind, 0.0)
            } else {
                MetricValue::Null
            };
            self.set_status(e, StatusCode::Surplus, changes);
            return;
        }

        let unfinished = if meta.in_process {
            StatusCode::InProgress
        } else {
            StatusCode::Expected
        };
        if is_numeric(kind) {
            let fact = self.value[i].as_f64().unwrap_or(0.0);
            let plan: f64 = h
                .out_entries(e)
                .map(|edge| self.required[h.edge(edge).to.idx()].as_f64().unwrap_or(0.0))
                .sum();
            self.required[i] = numeric_value(kind, plan);
            // Ничего не сделано и цель не задана: обеспечивать такому Результату пока нечего.
            let empty = plan.abs() <= EPS && fact.abs() <= EPS;
            let new_status = if plan > fact + EPS || empty {
                unfinished
            } else if (plan - fact).abs() <= EPS {
                StatusCode::Ok
            } else {
                StatusCode::Surplus
            };
            self.set_status(e, new_status, changes);
            return;
        }

        // Норма у связанных Запросов одна — она и есть норма Результата. Разные нормы одним текстом не сложить.
        let mut plans = h
            .out_entries(e)
            .map(|edge| &self.required[h.edge(edge).to.idx()])
            .filter(|plan| !plan.is_null());
        let plan = plans.next().cloned().unwrap_or(MetricValue::Null);
        let plan = if plans.all(|other| same_val(other, &plan)) {
            plan
        } else {
            MetricValue::Null
        };
        self.required[i] = plan;
        let satisfied = !self.value[i].is_null()
            && h.out_entries(e).all(|edge| {
                let target = h.edge(edge).to;
                let target_plan = &self.required[target.idx()];
                if target_plan.is_null() {
                    return true;
                }
                same_val(&self.value[i], target_plan)
            });
        let new_status = if satisfied {
            StatusCode::Ok
        } else if kind == MetricKind::Deadline {
            match self.value[i] {
                MetricValue::Deadline(date) | MetricValue::Date(date)
                    if date < local_clock(Utc::now()) =>
                {
                    StatusCode::Expected
                }
                _ => unfinished,
            }
        } else {
            unfinished
        };
        self.set_status(e, new_status, changes);
    }

    fn recompute_request(
        &mut self,
        h: &Hierarchy,
        e: EntryIx,
        changes: &mut Vec<(EntryIx, StatusCode, StatusCode)>,
    ) {
        let meta = h.object_metric(e);
        debug_assert_eq!(meta.direction, Direction::Request);
        let i = e.idx();
        let kind = self.metric_kind(h, e);

        // Время наступает само, источник ему не нужен.
        if let Some(status) = time_status(&self.required[i], local_clock(Utc::now()))
            .filter(|_| h.in_entries(e).next().is_none())
        {
            self.set_status(e, status, changes);
            return;
        }

        let given = Some(&self.given[i])
            .filter(|value| !value.is_null() && h.in_entries(e).next().is_none())
            .cloned();
        if is_numeric(kind) {
            // Процент передачи намеренно не применяется: связь всегда полная.
            let fact: f64 = h
                .in_entries(e)
                .map(|edge| self.value[h.edge(edge).from.idx()].as_f64().unwrap_or(0.0))
                .chain(given.as_ref().and_then(MetricValue::as_f64))
                .sum();
            let computed = numeric_value(kind, fact);
            self.value[i] = computed.clone();
            self.supplied[i] = computed.clone();
            self.fact[i] = computed;
            let plan = self.required[i].as_f64().unwrap_or(0.0);
            let status = if fact >= plan - EPS {
                StatusCode::Ok
            } else {
                StatusCode::Expected
            };
            // У Запроса избытка нет: Fact > Plan остаётся «Удовлетворён».
            self.set_status(e, status, changes);
            return;
        }

        if kind == MetricKind::Binary {
            let incoming: Vec<bool> = h
                .in_entries(e)
                .map(|edge| &self.value[h.edge(edge).from.idx()])
                .chain(&given)
                .filter_map(|value| match value {
                    MetricValue::Binary(value) => Some(*value),
                    _ => None,
                })
                .collect();
            let computed = if incoming.is_empty() {
                if self.required[i].is_null() {
                    MetricValue::Null
                } else {
                    MetricValue::Binary(false)
                }
            } else {
                // Несколько источников одного булева условия работают как «И».
                MetricValue::Binary(incoming.iter().all(|value| *value))
            };
            self.value[i] = computed.clone();
            self.supplied[i] = computed.clone();
            self.fact[i] = computed.clone();
            let status = if self.required[i].is_null() || same_val(&computed, &self.required[i]) {
                StatusCode::Ok
            } else {
                StatusCode::Expected
            };
            self.set_status(e, status, changes);
            return;
        }

        // Текстовые и прочие нечисловые условия принимают единственный источник
        // либо совпадающее значение нескольких источников.
        let incoming: Vec<MetricValue> = h
            .in_entries(e)
            .map(|edge| self.value[h.edge(edge).from.idx()].clone())
            .chain(given)
            .collect();
        let computed = incoming.first().cloned().unwrap_or(MetricValue::Null);
        let agrees = incoming.iter().all(|value| same_val(value, &computed));
        let computed = if agrees { computed } else { MetricValue::Null };
        self.value[i] = computed.clone();
        self.supplied[i] = computed.clone();
        self.fact[i] = computed.clone();
        let status = if self.required[i].is_null() || same_val(&computed, &self.required[i]) {
            StatusCode::Ok
        } else {
            StatusCode::Expected
        };
        self.set_status(e, status, changes);
    }

    /// Запросы, у которых с прошлого раза наступило время.
    pub fn mark_due(&mut self, h: &Hierarchy, now: DateTime<Utc>) -> bool {
        let due: Vec<EntryIx> = h
            .live_object_metrics()
            .filter(|e| {
                h.object_metric(*e).direction == Direction::Request
                    && h.in_entries(*e).next().is_none()
            })
            .filter(|e| {
                time_status(&self.required[e.idx()], now)
                    .is_some_and(|status| status != self.status[e.idx()])
            })
            .collect();
        due.iter().for_each(|e| self.mark_in(*e));
        !due.is_empty()
    }

    pub fn snapshot(&self, rev: u64) -> DynamicState {
        DynamicState {
            rev,
            value: self.value.clone(),
            required: self.required.clone(),
            max: self.max.clone(),
            fact: self.fact.clone(),
            status: self.status.clone(),
            stale: Vec::new(),
        }
    }
}

/// Дата и повтор удовлетворены с наступлением времени, срок — пока не прошёл.
fn time_status(required: &MetricValue, now: DateTime<Utc>) -> Option<StatusCode> {
    let satisfied = match required {
        MetricValue::Date(moment) => *moment <= now,
        MetricValue::Repeat(repeat) => repeat.next <= now,
        MetricValue::Deadline(moment) => *moment >= now,
        _ => return None,
    };
    Some(if satisfied {
        StatusCode::Ok
    } else {
        StatusCode::Expected
    })
}

fn is_numeric(kind: MetricKind) -> bool {
    matches!(
        kind,
        MetricKind::Number | MetricKind::Percentage | MetricKind::Duration
    )
}

fn numeric_value(kind: MetricKind, value: f64) -> MetricValue {
    match kind {
        MetricKind::Percentage => MetricValue::Percentage(value),
        MetricKind::Duration => MetricValue::Duration(value.round() as i64),
        _ => MetricValue::Number(value),
    }
}

fn same_val(left: &MetricValue, right: &MetricValue) -> bool {
    match (left, right) {
        (MetricValue::Number(a), MetricValue::Number(b)) => (a - b).abs() <= EPS,
        (MetricValue::Percentage(a), MetricValue::Percentage(b)) => (a - b).abs() <= EPS,
        (MetricValue::Duration(a), MetricValue::Duration(b)) => a == b,
        // «5», «5 » и «5,0» человек читает одинаково.
        (MetricValue::Text(a), MetricValue::Text(b)) => {
            let number = |text: &str| text.trim().replace(',', ".").parse::<f64>().ok();
            a.trim() == b.trim()
                || matches!((number(a), number(b)), (Some(a), Some(b)) if (a - b).abs() <= EPS)
        }
        _ => left == right,
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct DynamicState {
    pub rev: u64,
    pub value: Vec<MetricValue>,
    pub required: Vec<MetricValue>,
    pub max: Vec<Option<MetricValue>>,
    pub fact: Vec<MetricValue>,
    pub status: Vec<StatusCode>,
    /// Показатели, чей внешний источник давно не отвечал. Заполняет приложение; пусто — все свежие.
    pub stale: Vec<bool>,
}

impl PartialEq for DynamicState {
    fn eq(&self, other: &Self) -> bool {
        self.rev == other.rev
            && self.value.len() == other.value.len()
            && self.value == other.value
            && self.required == other.required
            && self.max == other.max
            && self.fact == other.fact
            && self.status == other.status
            && self.stale == other.stale
    }
}

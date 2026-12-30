//! Работа по Запросу: Процесс начинает сам, как только все показатели его Запроса удовлетворены.
//!
//! Решение описано в `docs/DECISIONS/ADR-019-start-by-request.md`.

mod control;
mod image;
mod image_worker;
mod start;
mod status;

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::app::spending::Spending;
use crate::app::{persistence, PolygramApp};

pub(crate) use control::RunControl;
pub(crate) use status::{RunLine, RunState};

/// Статусы по времени меняются сами, поэтому смотреть на них нужно и без событий.
const TICK: Duration = Duration::from_secs(1);

/// Показатели Запроса при прошлом взгляде: `None` — не удовлетворён, иначе его значение.
type Seen = BTreeMap<String, Option<String>>;

/// Хранится в разделе `production`: так же он назывался, когда работал только шаблон кристаллов.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct RunsSnapshot {
    paused: BTreeSet<String>,
    spending: Spending,
    /// У каждого компьютера своё: процессы запускает только один из них.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    seen: BTreeMap<String, Seen>,
    /// Папки прежних производств; при открытии карты они становятся папками своих узлов.
    #[serde(skip_serializing)]
    output_roots: BTreeMap<String, String>,
}

#[derive(Default)]
pub(crate) struct RunsState {
    data: RunsSnapshot,
    images: Vec<image::ImageJob>,
    /// Недавние запуски без расписания: предохранитель от процессов, которые запускают друг друга.
    recent: BTreeMap<String, VecDeque<Instant>>,
    last_tick: Option<Instant>,
}

impl RunsState {
    pub(crate) fn snapshot(&self) -> RunsSnapshot {
        RunsSnapshot {
            output_roots: BTreeMap::new(),
            ..self.data.clone()
        }
    }

    /// Возвращает папки прежних производств по номерам узлов.
    pub(crate) fn restore(&mut self, mut snapshot: RunsSnapshot) -> BTreeMap<String, String> {
        let folders = std::mem::take(&mut snapshot.output_roots);
        *self = Self {
            data: snapshot,
            ..Self::default()
        };
        folders
    }

    /// Общая часть карты пришла с другого компьютера.
    pub(crate) fn adopt(&mut self, snapshot: RunsSnapshot) {
        self.data = snapshot;
    }

    pub(crate) fn spending(&self) -> &Spending {
        &self.data.spending
    }

    pub(crate) fn spending_mut(&mut self) -> &mut Spending {
        &mut self.data.spending
    }

    pub(crate) fn creates_images(&self) -> bool {
        !self.images.is_empty()
    }

    pub(crate) fn stop_images(&mut self) {
        self.images.clear();
    }

    pub(crate) fn retain_live(&mut self, live: &BTreeSet<&str>) -> bool {
        let before = (self.data.paused.len(), self.data.seen.len());
        self.data.paused.retain(|id| live.contains(id.as_str()));
        self.data.seen.retain(|id, _| live.contains(id.as_str()));
        self.recent.retain(|id, _| live.contains(id.as_str()));
        before != (self.data.paused.len(), self.data.seen.len())
    }

    #[cfg(test)]
    pub(crate) fn pause_for_tests(&mut self, object_id: &str) {
        self.data.paused.insert(object_id.to_owned());
    }
}

impl PolygramApp {
    pub(crate) fn tick_runs(&mut self, ctx: &egui::Context) {
        self.poll_images();
        ctx.request_repaint_after(TICK);
        if self
            .runs
            .last_tick
            .is_some_and(|last| last.elapsed() < TICK)
        {
            return;
        }
        self.runs.last_tick = Some(Instant::now());
        self.look_at_requests();
    }

    fn look_at_requests(&mut self) {
        if self.engine.tick_time() {
            self.sync_canvas_from_engine();
        }
        // При общей карте процессы запускает один компьютер, иначе работа пошла бы дважды.
        if self.claude.starts_processes() && self.start_ready_processes() {
            persistence::save_now(self);
        }
    }
}

#[cfg(test)]
mod tests;

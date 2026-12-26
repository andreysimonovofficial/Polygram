//! Оперативное состояние производства: процессы, снимки и экскурсия.

use std::{
    collections::{BTreeMap, BTreeSet},
    process::Child,
    time::Instant,
};

use super::{
    model::{production_kind_rank, ActiveRunRecord, ProductionSnapshot},
    worker,
};

pub(super) struct ActiveRun {
    pub record: ActiveRunRecord,
    pub child: Option<Child>,
    pub started: Instant,
}

pub(super) struct TourState {
    pub object_ids: Vec<String>,
    pub index: usize,
    pub next_step: Instant,
    pub enterprise_id: String,
}

pub(crate) struct ProductionState {
    pub(super) data: ProductionSnapshot,
    pub(super) workers: BTreeMap<String, ActiveRun>,
    pub(super) tour: Option<TourState>,
    #[cfg(test)]
    pub(super) media_stub: bool,
    #[cfg(test)]
    pub(super) media_stub_failure: Option<String>,
}

impl Default for ProductionState {
    fn default() -> Self {
        Self {
            data: ProductionSnapshot::default(),
            workers: BTreeMap::new(),
            tour: None,
            #[cfg(test)]
            media_stub: false,
            #[cfg(test)]
            media_stub_failure: None,
        }
    }
}

impl ProductionState {
    /// Пауза узла без исполняемого шаблона: нужна только тестам других модулей.
    #[cfg(test)]
    pub(crate) fn pause_for_tests(&mut self, object_id: &str) {
        self.data.paused.insert(object_id.to_owned());
    }

    pub(crate) fn snapshot(&self) -> ProductionSnapshot {
        let mut snapshot = self.data.clone();
        snapshot.active_runs = self
            .workers
            .values()
            .map(|run| run.record.clone())
            .collect();
        snapshot
    }

    pub(crate) fn restore(&mut self, snapshot: ProductionSnapshot) {
        self.stop_workers();
        self.workers = snapshot
            .active_runs
            .iter()
            .cloned()
            .map(|record| {
                let process_id = record.process_id.clone();
                (
                    process_id,
                    ActiveRun {
                        record,
                        child: None,
                        started: Instant::now(),
                    },
                )
            })
            .collect();
        self.data = snapshot;
        self.tour = None;
    }

    /// Общая часть пришла с другого компьютера: идущие здесь запуски продолжаются.
    pub(crate) fn adopt(&mut self, snapshot: ProductionSnapshot) {
        self.data = snapshot;
    }

    pub(crate) fn active_process_ids(&self) -> BTreeSet<String> {
        self.workers.keys().cloned().collect()
    }

    pub(crate) fn stop_workers(&mut self) {
        for run in self.workers.values_mut() {
            if let Some(child) = run.child.as_mut() {
                worker::terminate(child);
            }
        }
        self.workers.clear();
    }

    pub(crate) fn retain_live(&mut self, live: &BTreeSet<&str>) -> bool {
        let before = self.snapshot();
        let dead_workers: Vec<String> = self
            .workers
            .keys()
            .filter(|process_id| !live.contains(process_id.as_str()))
            .cloned()
            .collect();
        for process_id in dead_workers {
            if let Some(mut run) = self.workers.remove(&process_id) {
                if let Some(child) = run.child.as_mut() {
                    worker::terminate(child);
                }
            }
        }
        self.data.bindings.retain(|process_id, binding| {
            live.contains(process_id.as_str()) && live.contains(binding.enterprise_id.as_str())
        });
        self.data
            .artifacts
            .retain(|artifact| live.contains(artifact.producer_process.as_str()));
        self.data
            .output_roots
            .retain(|id, _| live.contains(id.as_str()));
        self.data.paused.retain(|id| live.contains(id.as_str()));
        self.data
            .single_cycle
            .retain(|id| live.contains(id.as_str()));
        self.data.blocked.retain(|id| live.contains(id.as_str()));
        self.data
            .last_errors
            .retain(|id, _| live.contains(id.as_str()));
        if self
            .tour
            .as_ref()
            .is_some_and(|tour| !live.contains(tour.enterprise_id.as_str()))
        {
            self.tour = None;
        }
        before != self.snapshot()
    }

    pub(super) fn descendants(&self, object_id: &str) -> Vec<String> {
        let mut processes: Vec<String> = self
            .data
            .bindings
            .keys()
            .filter(|process_id| {
                let binding = &self.data.bindings[*process_id];
                binding.enterprise_id == object_id || *process_id == object_id
            })
            .cloned()
            .collect();
        processes.sort_by_key(|process_id| {
            self.data
                .bindings
                .get(process_id)
                .map(|binding| production_kind_rank(binding.kind))
                .unwrap_or(255)
        });
        processes
    }
}

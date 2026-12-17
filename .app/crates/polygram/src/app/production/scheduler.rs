//! ASAP-планировщик и наблюдение за изолированными генерациями.

use std::time::Duration;

use polygram_core::StatusCode;

use super::{
    model::{production_kind_rank, required_input_stage, ArtifactStatus, ProductionKind},
    worker,
};
use crate::app::PolygramApp;

const WORKER_TIMEOUT: Duration = Duration::from_secs(300);

impl PolygramApp {
    pub(super) fn requests_satisfied(&self, process_id: &str) -> bool {
        self.canvas
            .objects
            .iter()
            .find(|object| object.id == process_id)
            .is_some_and(|object| {
                object.requests.iter().all(|request| {
                    self.engine.values().status[request.ix as usize] == StatusCode::Ok
                })
            })
    }

    pub(super) fn start_ready_runs(&mut self) -> bool {
        let mut process_ids: Vec<String> = self.production.data.bindings.keys().cloned().collect();
        process_ids.sort_by_key(|process_id| {
            self.production
                .data
                .bindings
                .get(process_id)
                .map(|binding| production_kind_rank(binding.kind))
                .unwrap_or(255)
        });
        let config = self.voice.image_config();
        #[cfg(test)]
        let config_ready = config.missing_requirements().is_empty() || self.production.media_stub;
        #[cfg(not(test))]
        let config_ready = config.missing_requirements().is_empty();
        let mut changed = false;
        for process_id in process_ids {
            if self.production.workers.contains_key(&process_id)
                || self.production.data.blocked.contains(&process_id)
            {
                continue;
            }
            let single = self.production.data.single_cycle.contains(&process_id);
            if self.is_object_paused(&process_id) && !single {
                continue;
            }
            if !self.requests_satisfied(&process_id) {
                continue;
            }
            let Some(binding) = self.production.data.bindings.get(&process_id).cloned() else {
                continue;
            };
            if !self
                .production
                .data
                .output_roots
                .contains_key(&binding.enterprise_id)
            {
                continue;
            }
            if binding.kind == ProductionKind::CrystalMining && !config_ready {
                continue;
            }
            if binding.input_process.is_some() && !self.has_available_input(&process_id) {
                continue;
            }
            changed |= self.start_process_run(&process_id, &config);
        }
        changed
    }

    pub(super) fn has_available_input(&self, process_id: &str) -> bool {
        let Some(binding) = self.production.data.bindings.get(process_id) else {
            return false;
        };
        let Some(input_process) = binding.input_process.as_deref() else {
            return true;
        };
        let Some(stage) = required_input_stage(binding.kind) else {
            return true;
        };
        self.production.data.artifacts.iter().any(|artifact| {
            artifact.producer_process == input_process
                && artifact.stage == stage
                && artifact.status == ArtifactStatus::Available
        })
    }

    pub(super) fn poll_workers(&mut self) -> bool {
        let process_ids: Vec<String> = self.production.workers.keys().cloned().collect();
        let mut changed = false;
        for process_id in process_ids {
            let outcome = {
                let Some(run) = self.production.workers.get_mut(&process_id) else {
                    continue;
                };
                match worker::read_result(&run.record.result_path) {
                    Ok(Some(result)) => Some(Ok(result)),
                    Err(error) => Some(Err(error)),
                    Ok(None) => {
                        if run.child.is_none() {
                            Some(Err("Polygram был перезапущен до результата. Повторите шаг; вход не восстанавливается автоматически.".to_owned()))
                        } else if run.started.elapsed() >= WORKER_TIMEOUT {
                            if let Some(child) = run.child.as_mut() {
                                worker::terminate(child);
                            }
                            Some(Err(
                                "Время генерации истекло. Автоматический повтор не выполнялся."
                                    .to_owned(),
                            ))
                        } else {
                            match run
                                .child
                                .as_mut()
                                .and_then(|child| child.try_wait().ok().flatten())
                            {
                                Some(status) if !status.success() => Some(Err(format!(
                                    "Процесс генерации завершился с ошибкой: {status}"
                                ))),
                                Some(_) => {
                                    Some(Err("Процесс генерации завершился без terminal result."
                                        .to_owned()))
                                }
                                None => None,
                            }
                        }
                    }
                }
            };
            let Some(outcome) = outcome else {
                continue;
            };
            let Some(run) = self.production.workers.remove(&process_id) else {
                continue;
            };
            if let Some(mut child) = run.child {
                let _ = child.try_wait();
            }
            let input = run
                .record
                .input_run_id
                .as_deref()
                .and_then(|run_id| self.find_artifact(run_id, &process_id).cloned());
            match outcome {
                Ok(result) if result.success => {
                    self.finish_generation(&run.record, input.as_ref());
                }
                Ok(result) => self.fail_process(
                    &process_id,
                    input.as_ref(),
                    if result.error.is_empty() {
                        "Генерация завершилась без изображения.".to_owned()
                    } else {
                        result.error
                    },
                ),
                Err(error) => self.fail_process(&process_id, input.as_ref(), error),
            }
            changed = true;
        }
        changed
    }
}

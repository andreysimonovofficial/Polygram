//! Фактический статус выполнения для Sidebar и MCP.

use polygram_core::Direction;

use super::model::{ArtifactStage, ArtifactStatus};
use crate::app::PolygramApp;

impl PolygramApp {
    pub(crate) fn execution_status(&self, object_id: Option<&str>) -> serde_json::Value {
        let process_ids = match object_id {
            Some(id) => self.production_processes(id),
            None => self.production.data.bindings.keys().cloned().collect(),
        };
        let processes: Vec<serde_json::Value> = process_ids
            .iter()
            .filter_map(|process_id| {
                let binding = self.production.data.bindings.get(process_id)?;
                let blocked = self.production.data.blocked.contains(process_id);
                let paused = self.is_object_paused(process_id);
                let active = self.production.workers.get(process_id);
                let state = if blocked {
                    "error"
                } else if active.is_some() {
                    "running"
                } else if self.production.data.single_cycle.contains(process_id) {
                    "scheduled"
                } else if paused {
                    "paused"
                } else if self.requests_satisfied(process_id)
                    && self.has_available_input(process_id)
                {
                    "ready"
                } else {
                    "waiting_for_request"
                };
                let latest_artifact = self
                    .production
                    .data
                    .artifacts
                    .iter()
                    .rev()
                    .find(|artifact| artifact.producer_process == *process_id);
                let output_fact = self
                    .engine
                    .find_entry_in_direction(process_id, &binding.output_entry, Direction::Result)
                    .ok()
                    .and_then(|(_, entry)| self.engine.values().value[entry.idx()].as_f64())
                    .unwrap_or(0.0);
                Some(serde_json::json!({
                    "process_id": process_id,
                    "name": self.canvas.objects.iter().find(|object| &object.id == process_id).map(|object| object.name.clone()),
                    "kind": binding.kind,
                    "state": state,
                    "paused": paused,
                    "blocked": blocked,
                    "last_error": self.production.data.last_errors.get(process_id),
                    "active_run_id": active.map(|run| run.record.run_id.clone()),
                    "output_fact": output_fact,
                    "latest_artifact": latest_artifact.map(|artifact| serde_json::json!({
                        "run_id": artifact.run_id,
                        "stage": artifact.stage,
                        "status": artifact.status,
                        "path": artifact.path,
                        "exists": artifact.path.is_file(),
                    })),
                }))
            })
            .collect();
        let stored_results: Vec<serde_json::Value> = self
            .production
            .data
            .artifacts
            .iter()
            .filter(|artifact| {
                artifact.stage == ArtifactStage::StoredCrystal
                    && artifact.status == ArtifactStatus::Available
                    && artifact.path.is_file()
                    && object_id.is_none_or(|id| {
                        self.production
                            .data
                            .bindings
                            .get(&artifact.producer_process)
                            .is_some_and(|binding| binding.enterprise_id == id)
                    })
            })
            .map(|artifact| {
                serde_json::json!({
                    "run_id": artifact.run_id,
                    "process_id": artifact.producer_process,
                    "path": artifact.path,
                    "bytes": artifact.path.metadata().map(|metadata| metadata.len()).unwrap_or(0),
                })
            })
            .collect();
        let latest_successful_run = stored_results.last().map(|result| result["run_id"].clone());
        let has_confirmed_result = !stored_results.is_empty();
        let config = self.voice.image_config();
        let effective_base_url = if crate::app::voice::is_nim_visual_model(&config.model) {
            crate::app::voice::DEFAULT_LITELLM_BASE_URL.to_owned()
        } else {
            config.base_url.clone()
        };
        serde_json::json!({
            "object_id": object_id,
            "processes": processes,
            "stored_results": stored_results,
            "has_confirmed_result": has_confirmed_result,
            "latest_successful_run": latest_successful_run,
            "image_generation": {
                "provider": format!("{:?}", config.provider).to_lowercase(),
                "model": config.model,
                "configured_base_url": config.base_url,
                "effective_base_url": effective_base_url,
            },
            "truth_rule": "Команда запуска подтверждает только планирование. Успех можно объявлять только при has_confirmed_result=true и существующем файле. При state=error называть last_error."
        })
    }
}

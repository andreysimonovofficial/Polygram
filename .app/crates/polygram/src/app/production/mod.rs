//! Шаблонное производство: ASAP, остатки, артефакты и постоянные доказательства.

mod packaging;
mod template;
mod worker;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Child,
    time::{Duration, Instant},
};

use polygram_core::{Command, Direction, MetricValue, Scope, StatusCode};
use serde::{Deserialize, Serialize};

use crate::app::{
    PolygramApp, persistence,
    sidebar::state::{ChatAction, ChatActionKind, ChatWidget, MessageRole},
};

const WORKER_TIMEOUT: Duration = Duration::from_secs(300);
const TOUR_STEP_DELAY: Duration = Duration::from_millis(1100);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProductionKind {
    CrystalMining,
    CrystalPackaging,
    CrystalStorage,
}

fn production_kind_rank(kind: ProductionKind) -> u8 {
    match kind {
        ProductionKind::CrystalMining => 0,
        ProductionKind::CrystalPackaging => 1,
        ProductionKind::CrystalStorage => 2,
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct ProcessBinding {
    pub kind: ProductionKind,
    pub enterprise_id: String,
    pub output_entry: String,
    pub input_process: Option<String>,
    pub input_result_entry: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ArtifactStage {
    RawCrystal,
    BoxedCrystal,
    StoredCrystal,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ArtifactStatus {
    Available,
    Consumed,
    Failed,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Artifact {
    run_id: String,
    stage: ArtifactStage,
    producer_process: String,
    path: PathBuf,
    status: ArtifactStatus,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct ActiveRunRecord {
    run_id: String,
    process_id: String,
    operation: String,
    output_path: PathBuf,
    request_path: PathBuf,
    result_path: PathBuf,
    input_run_id: Option<String>,
}

struct ActiveRun {
    record: ActiveRunRecord,
    child: Option<Child>,
    started: Instant,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct ProductionSnapshot {
    bindings: BTreeMap<String, ProcessBinding>,
    output_roots: BTreeMap<String, PathBuf>,
    paused: BTreeSet<String>,
    single_cycle: BTreeSet<String>,
    blocked: BTreeSet<String>,
    last_errors: BTreeMap<String, String>,
    artifacts: Vec<Artifact>,
    active_runs: Vec<ActiveRunRecord>,
    next_run: u64,
}

struct TourState {
    object_ids: Vec<String>,
    index: usize,
    next_step: Instant,
    enterprise_id: String,
}

pub(crate) struct ProductionState {
    data: ProductionSnapshot,
    workers: BTreeMap<String, ActiveRun>,
    tour: Option<TourState>,
    #[cfg(test)]
    media_stub: bool,
    #[cfg(test)]
    media_stub_failure: Option<String>,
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

    fn descendants(&self, object_id: &str) -> Vec<String> {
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

#[derive(Clone, Copy, Debug)]
pub(crate) enum ProductionControl {
    Start,
    PauseToggle,
    SingleCycle,
    Retry,
}

impl PolygramApp {
    pub(crate) fn tick_production(&mut self) {
        self.tick_tour();
        let mut changed = self.poll_workers();
        changed |= self.start_ready_runs();
        if changed {
            self.sync_canvas_from_engine();
            persistence::save_now(self);
        }
    }

    pub(crate) fn control_production(
        &mut self,
        object_id: &str,
        control: ProductionControl,
    ) -> Result<String, String> {
        if object_id == "agent-poly" {
            return Err("Выберите Предприятие, Отдел или Процесс на карте.".to_owned());
        }
        let processes = self.production_processes(object_id);
        if processes.is_empty() {
            return Err("Для этого объекта нет исполняемого шаблона.".to_owned());
        }
        match control {
            ProductionControl::Start => {
                let missing = self.enterprise_requirements(object_id);
                if !missing.is_empty() {
                    self.append_production_notice(
                        object_id,
                        "Для запуска нужно завершить настройку.",
                        missing.clone(),
                        true,
                    );
                    return Ok(format!("Требуется: {}", missing.join(", ")));
                }
                self.production.data.paused.remove(object_id);
                self.append_agent_chat(
                    object_id,
                    "Запуск разрешён. Процессы начнут работу при удовлетворённом Запросе. Успех будет подтверждён только после сохранения файла.",
                    "production-start",
                    vec![ChatWidget::Status {
                        text: "Непрерывный режим · ASAP".to_owned(),
                    }],
                );
                Ok("Запуск разрешён; результат ожидается".to_owned())
            }
            ProductionControl::PauseToggle => {
                if self.production.data.paused.contains(object_id) {
                    self.production.data.paused.remove(object_id);
                    self.append_agent_chat(
                        object_id,
                        "Работа продолжена с сохранённого состояния.",
                        "production-resume",
                        Vec::new(),
                    );
                    Ok("Работа продолжена".to_owned())
                } else {
                    if self.is_object_paused_by_ancestor(object_id) {
                        return Err(
                            "Объект приостановлен родительским Предприятием или Отделом."
                                .to_owned(),
                        );
                    }
                    self.production.data.paused.insert(object_id.to_owned());
                    for process_id in &processes {
                        self.production.data.single_cycle.remove(process_id);
                    }
                    self.append_agent_chat(
                        object_id,
                        "Пауза. Новые шаги не запускаются; текущий запрос может завершиться. ПКМ по «Пауза» — один цикл.",
                        "production-pause",
                        Vec::new(),
                    );
                    Ok("Пауза включена".to_owned())
                }
            }
            ProductionControl::SingleCycle => {
                if !self.is_object_paused(object_id) {
                    return Err("Одиночный цикл через ПКМ доступен на паузе.".to_owned());
                }
                for process_id in &processes {
                    self.production.data.blocked.remove(process_id);
                    self.production.data.single_cycle.insert(process_id.clone());
                }
                self.append_agent_chat(
                    object_id,
                    "Разрешён один сквозной цикл. После него объект останется на паузе.",
                    "production-single-cycle",
                    Vec::new(),
                );
                Ok("Одиночный цикл разрешён".to_owned())
            }
            ProductionControl::Retry => {
                for process_id in &processes {
                    self.production.data.blocked.remove(process_id);
                    if self.is_object_paused(process_id) {
                        self.production.data.single_cycle.insert(process_id.clone());
                    }
                }
                self.append_agent_chat(
                    object_id,
                    "Повтор разрешён. Уже израсходованный ресурс не восстанавливается; будет использован новый доступный вход.",
                    "production-retry",
                    Vec::new(),
                );
                Ok("Повтор разрешён с новым расходником".to_owned())
            }
        }
    }

    pub(crate) fn execute_chat_action(&mut self, action: ChatAction) {
        let result = match action.kind {
            ChatActionKind::StartEnterprise { enterprise_id } => self
                .control_production(&enterprise_id, ProductionControl::Start)
                .map(|_| ()),
            ChatActionKind::TourEnterprise { enterprise_id } => {
                self.start_production_tour(&enterprise_id);
                Ok(())
            }
            ChatActionKind::ChooseFolder { enterprise_id } => {
                self.choose_enterprise_folder(&enterprise_id)
            }
            ChatActionKind::RetryProcess { process_id } => self
                .control_production(&process_id, ProductionControl::Retry)
                .map(|_| ()),
            ChatActionKind::SaveSecret {
                target_id,
                provider,
            } => {
                let input_id = format!("secret:{target_id}:{provider}");
                let secret = self
                    .sidebar
                    .secret_inputs
                    .remove(&input_id)
                    .unwrap_or_default();
                match self.voice.save_provider_secret(&provider, &secret) {
                    Ok(()) => {
                        self.append_agent_chat(
                            &target_id,
                            format!(
                                "Секрет провайдера {provider} сохранён. Значение не записывается в историю."
                            ),
                            "secret-saved",
                            Vec::new(),
                        );
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            ChatActionKind::OpenPath { path } => open_path(&path),
        };
        if let Err(error) = result {
            self.append_agent_chat(
                "agent-poly",
                format!("Действие не выполнено: {error}"),
                "production-action-error",
                Vec::new(),
            );
        }
        persistence::save_now(self);
    }

    fn production_processes(&self, object_id: &str) -> Vec<String> {
        self.production
            .data
            .bindings
            .keys()
            .filter(|process_id| {
                if process_id.as_str() == object_id {
                    return true;
                }
                let mut current = self
                    .canvas
                    .objects
                    .iter()
                    .find(|object| &object.id == *process_id)
                    .and_then(|object| object.parent.clone());
                let mut visited = BTreeSet::new();
                while let Some(id) = current {
                    if id == object_id {
                        return true;
                    }
                    if !visited.insert(id.clone()) {
                        break;
                    }
                    current = self
                        .canvas
                        .objects
                        .iter()
                        .find(|object| object.id == id)
                        .and_then(|object| object.parent.clone());
                }
                false
            })
            .cloned()
            .collect()
    }

    fn enterprise_requirements(&self, object_id: &str) -> Vec<String> {
        let mut missing = Vec::new();
        let enterprise_id = self
            .production_processes(object_id)
            .first()
            .and_then(|process_id| {
                self.production
                    .data
                    .bindings
                    .get(process_id)
                    .map(|binding| binding.enterprise_id.clone())
            })
            .unwrap_or_else(|| object_id.to_owned());
        if !self
            .production
            .data
            .output_roots
            .contains_key(&enterprise_id)
        {
            missing.push("папка результатов".to_owned());
        }
        let config = self.voice.image_config();
        missing.extend(config.missing_requirements());
        missing
    }

    pub(crate) fn choose_enterprise_folder(&mut self, enterprise_id: &str) -> Result<(), String> {
        let selected = rfd::FileDialog::new()
            .set_title("Папка результатов Предприятия")
            .pick_folder();
        let Some(path) = selected else {
            return Ok(());
        };
        self.set_enterprise_folder(enterprise_id, path)
    }

    pub(crate) fn set_enterprise_folder(
        &mut self,
        enterprise_id: &str,
        path: PathBuf,
    ) -> Result<(), String> {
        let path = if path.is_absolute() {
            path
        } else {
            std::env::current_dir()
                .map_err(|error| format!("Не удалось определить рабочую папку: {error}"))?
                .join(path)
        };
        std::fs::create_dir_all(&path)
            .map_err(|error| format!("Не удалось создать выбранную папку: {error}"))?;
        self.production
            .data
            .output_roots
            .insert(enterprise_id.to_owned(), path.clone());
        self.append_agent_chat(
            enterprise_id,
            "Папка результатов настроена.".to_owned(),
            "production-folder",
            vec![ChatWidget::File {
                title: "Рабочая папка".to_owned(),
                path: path.to_string_lossy().into_owned(),
                open_label: "Показать в папке".to_owned(),
            }],
        );
        persistence::save_now(self);
        Ok(())
    }

    fn is_object_paused_by_ancestor(&self, object_id: &str) -> bool {
        let mut current = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == object_id)
            .and_then(|object| object.parent.clone());
        let mut visited = BTreeSet::new();
        while let Some(id) = current {
            if !visited.insert(id.clone()) {
                break;
            }
            if self.production.data.paused.contains(&id) {
                return true;
            }
            current = self
                .canvas
                .objects
                .iter()
                .find(|object| object.id == id)
                .and_then(|object| object.parent.clone());
        }
        false
    }

    pub(crate) fn is_object_paused(&self, object_id: &str) -> bool {
        self.production.data.paused.contains(object_id)
            || self.is_object_paused_by_ancestor(object_id)
    }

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

    fn requests_satisfied(&self, process_id: &str) -> bool {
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

    fn start_ready_runs(&mut self) -> bool {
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

    fn has_available_input(&self, process_id: &str) -> bool {
        let Some(binding) = self.production.data.bindings.get(process_id) else {
            return false;
        };
        let Some(input_process) = binding.input_process.as_deref() else {
            return true;
        };
        let stage = match binding.kind {
            ProductionKind::CrystalPackaging => ArtifactStage::RawCrystal,
            ProductionKind::CrystalStorage => ArtifactStage::BoxedCrystal,
            ProductionKind::CrystalMining => return true,
        };
        self.production.data.artifacts.iter().any(|artifact| {
            artifact.producer_process == input_process
                && artifact.stage == stage
                && artifact.status == ArtifactStatus::Available
        })
    }

    fn start_process_run(
        &mut self,
        process_id: &str,
        config: &crate::app::voice::MediaConfig,
    ) -> bool {
        let Some(binding) = self.production.data.bindings.get(process_id).cloned() else {
            return false;
        };
        let input_index = binding.input_process.as_deref().and_then(|input_process| {
            let stage = match binding.kind {
                ProductionKind::CrystalPackaging => ArtifactStage::RawCrystal,
                ProductionKind::CrystalStorage => ArtifactStage::BoxedCrystal,
                ProductionKind::CrystalMining => return None,
            };
            self.production.data.artifacts.iter().position(|artifact| {
                artifact.producer_process == input_process
                    && artifact.stage == stage
                    && artifact.status == ArtifactStatus::Available
            })
        });
        if binding.input_process.is_some() && input_index.is_none() {
            return false;
        }
        let input = input_index.map(|index| self.production.data.artifacts[index].clone());
        let run_id = input.as_ref().map_or_else(
            || {
                self.production.data.next_run += 1;
                format!("run-{:06}", self.production.data.next_run)
            },
            |artifact| artifact.run_id.clone(),
        );
        let Some(root) = self
            .production
            .data
            .output_roots
            .get(&binding.enterprise_id)
            .cloned()
        else {
            return false;
        };
        let file_name = match binding.kind {
            ProductionKind::CrystalMining => "crystal.png",
            ProductionKind::CrystalPackaging | ProductionKind::CrystalStorage => "boxed.png",
        };
        let output_path = root
            .join(&binding.enterprise_id)
            .join(process_id)
            .join(&run_id)
            .join(file_name);
        let Some(parent) = output_path.parent() else {
            return false;
        };
        if let Err(error) = std::fs::create_dir_all(parent) {
            self.fail_process(
                process_id,
                input.as_ref(),
                format!("Папка недоступна: {error}"),
            );
            return true;
        }

        if let Some(input) = input.as_ref() {
            let Some(input_process) = binding.input_process.as_deref() else {
                return false;
            };
            let Some(entry) = binding.input_result_entry.as_deref() else {
                return false;
            };
            if let Err(error) = self.adjust_result_fact(input_process, entry, -1.0) {
                self.append_agent_chat(
                    process_id,
                    format!("Шаг не начат: {error}"),
                    "production-input-error",
                    Vec::new(),
                );
                return true;
            }
            if let Some(index) = input_index {
                self.production.data.artifacts[index].status = ArtifactStatus::Consumed;
            }
        }
        self.production.data.single_cycle.remove(process_id);
        self.production.data.last_errors.remove(process_id);
        let _ = self.engine.apply(
            Scope::Root,
            Command::SetInProcess {
                object: process_id.to_owned(),
                entry: binding.output_entry.clone(),
                in_process: true,
            },
        );
        self.append_agent_chat(
            process_id,
            match binding.kind {
                ProductionKind::CrystalMining => {
                    "Получен запрос. Генерирую кристалл случайного цвета.".to_owned()
                }
                ProductionKind::CrystalPackaging => {
                    "Получен кристалл. Вход списан; добавляю рамку и фильтр упаковки локально, без нового запроса к модели."
                        .to_owned()
                }
                ProductionKind::CrystalStorage => {
                    "Получен упакованный кристалл. Вход списан; сохраняю файл на Склад.".to_owned()
                }
            },
            "production-step-started",
            vec![ChatWidget::Status {
                text: format!("Выполнение {run_id}"),
            }],
        );
        self.focus_and_select(process_id);

        if binding.kind == ProductionKind::CrystalStorage {
            self.finish_storage(process_id, input.as_ref(), &output_path);
            return true;
        }

        let download_path = output_path.with_extension("download");
        if binding.kind == ProductionKind::CrystalPackaging {
            let record = ActiveRunRecord {
                run_id: run_id.clone(),
                process_id: process_id.to_owned(),
                operation: "package".to_owned(),
                output_path: output_path.clone(),
                request_path: PathBuf::new(),
                result_path: PathBuf::new(),
                input_run_id: input.as_ref().map(|artifact| artifact.run_id.clone()),
            };
            #[cfg(test)]
            if self.production.media_stub_failure.as_deref() == Some(process_id) {
                self.fail_process(
                    process_id,
                    input.as_ref(),
                    "Тестовый сбой локальной упаковки".to_owned(),
                );
                return true;
            }
            let Some(input) = input.as_ref() else {
                self.fail_process(process_id, None, "Не найден исходный кристалл.".to_owned());
                return true;
            };
            match packaging::package_image(&input.path, &download_path) {
                Ok(()) => self.finish_generation(&record, Some(input)),
                Err(error) => self.fail_process(process_id, Some(input), error),
            }
            return true;
        }
        let operation = "mine";
        let prompt = {
            const COLORS: [&str; 8] = [
                "ruby red",
                "sapphire blue",
                "emerald green",
                "amethyst purple",
                "golden yellow",
                "aqua cyan",
                "rose pink",
                "obsidian black with violet reflections",
            ];
            let color = COLORS[rand::random_range(0..COLORS.len())];
            format!(
                "{}\nThe requested crystal color for this run is {color}.",
                worker::MINE_PROMPT
            )
        };
        #[cfg(test)]
        if self.production.media_stub {
            let record = ActiveRunRecord {
                run_id: run_id.clone(),
                process_id: process_id.to_owned(),
                operation: operation.to_owned(),
                output_path: output_path.clone(),
                request_path: PathBuf::new(),
                result_path: PathBuf::new(),
                input_run_id: input.as_ref().map(|artifact| artifact.run_id.clone()),
            };
            if self.production.media_stub_failure.as_deref() == Some(process_id) {
                self.fail_process(
                    process_id,
                    input.as_ref(),
                    "Тестовый сбой генерации".to_owned(),
                );
            } else {
                let image = image::RgbaImage::from_pixel(4, 4, image::Rgba([80, 40, 160, 255]));
                if let Err(error) = image.save_with_format(&download_path, image::ImageFormat::Png)
                {
                    self.fail_process(process_id, input.as_ref(), error.to_string());
                } else {
                    self.finish_generation(&record, input.as_ref());
                }
            }
            return true;
        }
        match worker::spawn(
            config,
            &run_id,
            process_id,
            operation,
            &prompt,
            input.as_ref().map(|artifact| artifact.path.as_path()),
            &download_path,
        ) {
            Ok(spawned) => {
                let record = ActiveRunRecord {
                    run_id,
                    process_id: process_id.to_owned(),
                    operation: operation.to_owned(),
                    output_path,
                    request_path: spawned.request_path,
                    result_path: spawned.result_path,
                    input_run_id: input.map(|artifact| artifact.run_id),
                };
                self.production.workers.insert(
                    process_id.to_owned(),
                    ActiveRun {
                        record,
                        child: Some(spawned.child),
                        started: Instant::now(),
                    },
                );
            }
            Err(error) => self.fail_process(process_id, input.as_ref(), error),
        }
        true
    }

    fn poll_workers(&mut self) -> bool {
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

    fn find_artifact(&self, run_id: &str, consumer_process: &str) -> Option<&Artifact> {
        let binding = self.production.data.bindings.get(consumer_process)?;
        let input_process = binding.input_process.as_deref()?;
        self.production.data.artifacts.iter().find(|artifact| {
            artifact.run_id == run_id && artifact.producer_process == input_process
        })
    }

    fn finish_generation(&mut self, record: &ActiveRunRecord, input: Option<&Artifact>) {
        let download_path = record.output_path.with_extension("download");
        if let Err(error) = validate_png(&download_path, &record.output_path) {
            self.fail_process(&record.process_id, input, error);
            return;
        }
        let _ = std::fs::remove_file(download_path);
        let Some(binding) = self
            .production
            .data
            .bindings
            .get(&record.process_id)
            .cloned()
        else {
            return;
        };
        let stage = if binding.kind == ProductionKind::CrystalMining {
            ArtifactStage::RawCrystal
        } else {
            ArtifactStage::BoxedCrystal
        };
        let _ = self.engine.apply_batch(
            Scope::Root,
            vec![Command::SetInProcess {
                object: record.process_id.clone(),
                entry: binding.output_entry.clone(),
                in_process: false,
            }],
        );
        if let Err(error) = self.adjust_result_fact(&record.process_id, &binding.output_entry, 1.0)
        {
            self.fail_process(&record.process_id, input, error);
            return;
        }
        self.production.data.artifacts.push(Artifact {
            run_id: record.run_id.clone(),
            stage,
            producer_process: record.process_id.clone(),
            path: record.output_path.clone(),
            status: ArtifactStatus::Available,
        });
        let path = record.output_path.to_string_lossy().into_owned();
        let widget = if binding.kind == ProductionKind::CrystalMining {
            ChatWidget::Image {
                title: "Кристалл создан".to_owned(),
                path,
                alt: "Открыть исходное изображение".to_owned(),
            }
        } else {
            ChatWidget::Comparison {
                title: "Исходный кристалл → кристалл в коробке".to_owned(),
                before_path: input
                    .map(|artifact| artifact.path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                after_path: path,
            }
        };
        self.append_agent_chat(
            &record.process_id,
            "Преобразование завершено. Результат увеличен на 1.".to_owned(),
            "production-evidence",
            vec![widget],
        );
        self.production.data.last_errors.remove(&record.process_id);
        self.focus_and_select(&record.process_id);
    }

    fn finish_storage(&mut self, process_id: &str, input: Option<&Artifact>, output_path: &Path) {
        let Some(input) = input else {
            self.fail_process(process_id, None, "Не найден упакованный PNG.".to_owned());
            return;
        };
        let Some(binding) = self.production.data.bindings.get(process_id).cloned() else {
            return;
        };
        if let Err(error) = atomic_copy(&input.path, output_path) {
            self.fail_process(process_id, Some(input), error);
            return;
        }
        let _ = self.engine.apply(
            Scope::Root,
            Command::SetInProcess {
                object: process_id.to_owned(),
                entry: binding.output_entry.clone(),
                in_process: false,
            },
        );
        if let Err(error) = self.adjust_result_fact(process_id, &binding.output_entry, 1.0) {
            self.fail_process(process_id, Some(input), error);
            return;
        }
        self.production.data.artifacts.push(Artifact {
            run_id: input.run_id.clone(),
            stage: ArtifactStage::StoredCrystal,
            producer_process: process_id.to_owned(),
            path: output_path.to_path_buf(),
            status: ArtifactStatus::Available,
        });
        self.append_agent_chat(
            process_id,
            "Упакованный кристалл сохранён на Складе. Исходный кристалл отдельно не складируется."
                .to_owned(),
            "production-storage-evidence",
            vec![ChatWidget::File {
                title: "Файл в коробке".to_owned(),
                path: output_path.to_string_lossy().into_owned(),
                open_label: "Открыть".to_owned(),
            }],
        );
        self.production.data.last_errors.remove(process_id);
        self.append_agent_chat(
            "agent-poly",
            format!(
                "Подтверждён сохранённый результат Процесса #{process_id}: {}",
                output_path.to_string_lossy()
            ),
            "production-poly-success",
            Vec::new(),
        );
        self.focus_and_select(process_id);
    }

    fn fail_process(&mut self, process_id: &str, input: Option<&Artifact>, error: String) {
        self.production.data.blocked.insert(process_id.to_owned());
        self.production
            .data
            .last_errors
            .insert(process_id.to_owned(), error.clone());
        if let Some(input) = input {
            if let Some(artifact) = self.production.data.artifacts.iter_mut().find(|artifact| {
                artifact.run_id == input.run_id
                    && artifact.producer_process == input.producer_process
            }) {
                artifact.status = ArtifactStatus::Failed;
            }
        }
        if let Some(binding) = self.production.data.bindings.get(process_id).cloned() {
            let _ = self.engine.apply(
                Scope::Root,
                Command::SetInProcess {
                    object: process_id.to_owned(),
                    entry: binding.output_entry,
                    in_process: false,
                },
            );
        }
        self.append_agent_chat(
            process_id,
            format!("Ошибка: {error}\nИзрасходованный вход не возвращён. Автоматического повтора не было."),
            "production-error",
            vec![ChatWidget::Actions {
                actions: vec![ChatAction {
                    id: format!("retry:{process_id}"),
                    label: "Повторить шаг".to_owned(),
                    kind: ChatActionKind::RetryProcess {
                        process_id: process_id.to_owned(),
                    },
                }],
            }],
        );
        self.append_agent_chat(
            "agent-poly",
            format!(
                "Выполнение остановлено с ошибкой в Процессе #{process_id}: {error}. Успешный результат не подтверждён."
            ),
            "production-poly-error",
            vec![ChatWidget::Status {
                text: "Статус: ошибка, автоматический повтор не выполнялся".to_owned(),
            }],
        );
        self.focus_and_select(process_id);
    }

    fn adjust_result_fact(
        &mut self,
        process_id: &str,
        entry: &str,
        delta: f64,
    ) -> Result<(), String> {
        let (_, entry_ix) = self
            .engine
            .find_entry_in_direction(process_id, entry, Direction::Result)
            .map_err(|error| error.to_string())?;
        let current = self.engine.values().value[entry_ix.idx()]
            .as_f64()
            .unwrap_or(0.0);
        let next = current + delta;
        if next < -f64::EPSILON {
            return Err("Недостаточно фактического остатка для списания.".to_owned());
        }
        self.engine
            .apply(
                Scope::Root,
                Command::SetValue {
                    object: process_id.to_owned(),
                    entry: entry.to_owned(),
                    value: MetricValue::Number(next.max(0.0)),
                },
            )
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn focus_and_select(&mut self, object_id: &str) {
        self.selected_objects = vec![object_id.to_owned()];
        self.sidebar.select_target(object_id.to_owned());
        self.focus_object(object_id.to_owned());
    }

    fn append_production_notice(
        &mut self,
        enterprise_id: &str,
        text: &str,
        missing: Vec<String>,
        choose_folder: bool,
    ) {
        let mut actions = Vec::new();
        if choose_folder {
            actions.push(ChatAction {
                id: format!("choose-folder:{enterprise_id}"),
                label: "Выбрать папку".to_owned(),
                kind: ChatActionKind::ChooseFolder {
                    enterprise_id: enterprise_id.to_owned(),
                },
            });
        }
        self.append_agent_chat(
            enterprise_id,
            format!("{text}\nТребуется: {}", missing.join(", ")),
            "production-requirements",
            vec![ChatWidget::Actions { actions }],
        );
    }

    pub(crate) fn append_agent_chat(
        &mut self,
        target_id: &str,
        text: impl Into<String>,
        event_prefix: &str,
        widgets: Vec<ChatWidget>,
    ) {
        let event_id =
            crate::app::sources::model::unique_id(&format!("{event_prefix}-{target_id}"));
        self.sidebar.append_widget_message_once(
            target_id,
            MessageRole::Agent,
            text.into(),
            event_id,
            widgets,
        );
        if !self.sidebar.pinned {
            self.sidebar.pinned = true;
            self.sidebar.tree_preview = false;
            self.sidebar.process_preview = true;
        }
    }

    fn start_production_tour(&mut self, enterprise_id: &str) {
        let mut object_ids = vec![enterprise_id.to_owned()];
        object_ids.extend(self.production.descendants(enterprise_id));
        self.production.tour = Some(TourState {
            object_ids,
            index: 0,
            next_step: Instant::now(),
            enterprise_id: enterprise_id.to_owned(),
        });
        self.append_agent_chat(
            "agent-poly",
            "Начинаю краткую экскурсию по созданному Предприятию.".to_owned(),
            "production-tour-start",
            Vec::new(),
        );
    }

    fn tick_tour(&mut self) {
        let Some(tour) = self.production.tour.as_mut() else {
            return;
        };
        if tour.next_step > Instant::now() {
            return;
        }
        if tour.index >= tour.object_ids.len() {
            let enterprise_id = tour.enterprise_id.clone();
            self.production.tour = None;
            self.append_agent_chat(
                &enterprise_id,
                "Экскурсия завершена. Можно запускать производство.".to_owned(),
                "production-tour-finished",
                production_start_actions(&enterprise_id),
            );
            return;
        }
        let object_id = tour.object_ids[tour.index].clone();
        tour.index += 1;
        tour.next_step = Instant::now() + TOUR_STEP_DELAY;
        if let Some(object) = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == object_id)
            .cloned()
        {
            self.focus_and_select(&object_id);
            self.append_agent_chat(
                "agent-poly",
                format!("{} — {}", object.name, object.description),
                "production-tour-step",
                Vec::new(),
            );
        }
    }
}

pub(crate) fn production_start_actions(enterprise_id: &str) -> Vec<ChatWidget> {
    vec![ChatWidget::Actions {
        actions: vec![
            ChatAction {
                id: format!("tour:{enterprise_id}"),
                label: "Провести экскурсию".to_owned(),
                kind: ChatActionKind::TourEnterprise {
                    enterprise_id: enterprise_id.to_owned(),
                },
            },
            ChatAction {
                id: format!("start:{enterprise_id}"),
                label: "Запустить".to_owned(),
                kind: ChatActionKind::StartEnterprise {
                    enterprise_id: enterprise_id.to_owned(),
                },
            },
        ],
    }]
}

fn validate_png(source: &Path, destination: &Path) -> Result<(), String> {
    let decoded = decode_image(source)
        .map_err(|error| format!("Модель вернула некорректное изображение: {error}"))?;
    let temporary = destination.with_extension("png.tmp");
    decoded
        .save_with_format(&temporary, image::ImageFormat::Png)
        .map_err(|error| format!("Не удалось закодировать PNG: {error}"))?;
    std::fs::rename(&temporary, destination)
        .map_err(|error| format!("Не удалось атомарно сохранить PNG: {error}"))
}

fn decode_image(source: &Path) -> Result<image::DynamicImage, String> {
    image::ImageReader::open(source)
        .map_err(|error| error.to_string())?
        .with_guessed_format()
        .map_err(|error| error.to_string())?
        .decode()
        .map_err(|error| error.to_string())
}

fn atomic_copy(source: &Path, destination: &Path) -> Result<(), String> {
    let decoded =
        decode_image(source).map_err(|error| format!("Входной PNG повреждён: {error}"))?;
    let temporary = destination.with_extension("png.tmp");
    decoded
        .save_with_format(&temporary, image::ImageFormat::Png)
        .map_err(|error| format!("Не удалось подготовить файл Склада: {error}"))?;
    std::fs::rename(&temporary, destination)
        .map_err(|error| format!("Не удалось сохранить файл Склада: {error}"))
}

#[cfg(test)]
mod tests;

fn open_path(path: &str) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("Путь к файлу пуст.".to_owned());
    }
    #[cfg(windows)]
    std::process::Command::new("explorer")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось открыть путь: {error}"))
}

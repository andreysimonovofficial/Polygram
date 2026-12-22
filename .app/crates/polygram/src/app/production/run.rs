//! Подготовка и запуск одного производственного шага.

use std::{path::PathBuf, time::Instant};

use polygram_core::{Command, Scope};

use super::{
    model::{required_input_stage, ActiveRunRecord, ArtifactStatus, ProductionKind},
    packaging, prompt,
    state::ActiveRun,
    worker,
};
use crate::app::{
    sidebar::{sessions::SessionStatus, state::ChatWidget},
    voice::MediaConfig,
    PolygramApp,
};

impl PolygramApp {
    pub(super) fn start_process_run(&mut self, process_id: &str, config: &MediaConfig) -> bool {
        let Some(binding) = self.production.data.bindings.get(process_id).cloned() else {
            return false;
        };
        let input_index = binding.input_process.as_deref().and_then(|input_process| {
            let stage = required_input_stage(binding.kind)?;
            self.production.data.artifacts.iter().position(|artifact| {
                artifact.producer_process == input_process
                    && artifact.stage == stage
                    && artifact.status == ArtifactStatus::Available
            })
        });
        if binding.input_process.is_some()
            && (input_index.is_none() || binding.input_result_entry.is_none())
        {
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
        self.sidebar.begin_production_session(
            process_id,
            &run_id,
            binding.input_process.as_deref(),
        );
        if let Err(error) = std::fs::create_dir_all(parent) {
            self.fail_process(
                process_id,
                input.as_ref(),
                format!("Папка недоступна: {error}"),
            );
            return true;
        }

        if input.is_some() {
            let (Some(input_process), Some(entry)) = (
                binding.input_process.as_deref(),
                binding.input_result_entry.as_deref(),
            ) else {
                return false;
            };
            if let Err(error) = self.adjust_result_fact(input_process, entry, -1.0) {
                self.finish_cycle_chat(
                    process_id,
                    format!("Шаг не начат: {error}"),
                    "production-input-error",
                    Vec::new(),
                    SessionStatus::Error,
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
        self.append_cycle_chat(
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
        let prompt = prompt::mining_prompt();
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
}

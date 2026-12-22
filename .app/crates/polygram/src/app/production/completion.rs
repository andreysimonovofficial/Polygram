//! Завершение шагов, остатки, доказательства и ошибки без авторетрая.

use std::path::Path;

use polygram_core::{Command, Direction, MetricValue, Scope};

use super::{
    artifact_io::{atomic_copy, validate_png},
    model::{ActiveRunRecord, Artifact, ArtifactStage, ArtifactStatus},
};
use crate::app::{
    sidebar::sessions::SessionStatus,
    sidebar::state::{ChatAction, ChatActionKind, ChatWidget},
    PolygramApp,
};

impl PolygramApp {
    pub(super) fn find_artifact(&self, run_id: &str, consumer_process: &str) -> Option<&Artifact> {
        let binding = self.production.data.bindings.get(consumer_process)?;
        let input_process = binding.input_process.as_deref()?;
        self.production.data.artifacts.iter().find(|artifact| {
            artifact.run_id == run_id && artifact.producer_process == input_process
        })
    }

    pub(super) fn finish_generation(&mut self, record: &ActiveRunRecord, input: Option<&Artifact>) {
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
        let stage = if binding.kind == super::model::ProductionKind::CrystalMining {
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
        let widget = if binding.kind == super::model::ProductionKind::CrystalMining {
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
        self.finish_cycle_chat(
            &record.process_id,
            "Преобразование завершено. Результат увеличен на 1.".to_owned(),
            "production-evidence",
            vec![widget],
            SessionStatus::Done,
        );
        self.production.data.last_errors.remove(&record.process_id);
        self.focus_and_select(&record.process_id);
    }

    pub(super) fn finish_storage(
        &mut self,
        process_id: &str,
        input: Option<&Artifact>,
        output_path: &Path,
    ) {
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
        self.finish_cycle_chat(
            process_id,
            "Упакованный кристалл сохранён на Складе. Исходный кристалл отдельно не складируется."
                .to_owned(),
            "production-storage-evidence",
            vec![ChatWidget::File {
                title: "Файл в коробке".to_owned(),
                path: output_path.to_string_lossy().into_owned(),
                open_label: "Открыть".to_owned(),
            }],
            SessionStatus::Done,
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

    pub(super) fn fail_process(
        &mut self,
        process_id: &str,
        input: Option<&Artifact>,
        error: String,
    ) {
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
        self.finish_cycle_chat(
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
            SessionStatus::Error,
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

    pub(super) fn adjust_result_fact(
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
}

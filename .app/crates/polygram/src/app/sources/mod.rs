//! Универсальные подключения API: реестр, фоновая синхронизация и окна настройки.

pub mod binding_targets;
pub mod editor;
pub mod editor_window;
pub mod metric_detail;
pub mod model;
pub mod service;
pub mod window;

use serde::{Deserialize, Serialize};

use self::editor::SourceDraft;
use self::model::{BoundValueUpdate, FetchPurpose, MetricBinding, RefreshMode, SourceRegistry};
use self::service::SourceService;

/// Восстанавливаемая часть окна источников.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SourcesView {
    pub open: bool,
    pub search: String,
    pub selected_source: Option<String>,
    pub selected_metric: Option<String>,
    #[serde(default)]
    pub window_position: Option<[f32; 2]>,
    #[serde(default)]
    pub window_size: Option<[f32; 2]>,
}

/// Сохраняемое состояние подсистемы источников.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourcesSnapshot {
    pub registry: SourceRegistry,
    pub view: SourcesView,
}

/// Временные состояния окон, которые не нужно восстанавливать после перезапуска.
#[derive(Default)]
pub struct SourcesUiState {
    pub view: SourcesView,
    pub editor: Option<SourceDraft>,
    pub editor_position: Option<[f32; 2]>,
    pub confirm_delete: Option<SourceDeleteConfirmation>,
    pub pending_binding: Option<MetricBinding>,
    pub binding_selection: Option<MetricBinding>,
    /// Подключения, отмеченные для групповых действий (не сохраняется).
    pub selected_sources: Vec<String>,
    /// Подключение, которое пользователь сейчас перетаскивает в списке.
    pub dragging_source: Option<String>,
    /// Скрыта ли сводная очередь непривязанных показателей (не сохраняется).
    pub awaiting_bindings_collapsed: bool,
    /// Отдельный поиск внешних значений для текущей привязки.
    pub binding_search: String,
}

/// Действие удаления, ожидающее подтверждения пользователя.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceDeleteConfirmation {
    /// Идентификаторы подключений, выбранных для удаления.
    pub source_ids: Vec<String>,
    /// Удалить записи и их историю, а не только отключить подключения.
    pub permanent: bool,
}

/// Подсистема источников объединяет сохраняемые данные, worker-ы и состояние окон.
pub struct SourcesState {
    registry: SourceRegistry,
    service: SourceService,
    pub ui: SourcesUiState,
    startup_pending: bool,
    pending_updates: Vec<BoundValueUpdate>,
}

impl SourcesState {
    /// Создаёт пустую подсистему с обновлением всех источников после первого кадра.
    pub fn new() -> Self {
        Self {
            registry: SourceRegistry::default(),
            service: SourceService::new(),
            ui: SourcesUiState::default(),
            startup_pending: true,
            pending_updates: Vec::new(),
        }
    }

    /// Восстанавливает реестр и вид окна; сетевые запросы начинаются заново.
    pub fn from_snapshot(snapshot: SourcesSnapshot) -> Self {
        Self {
            registry: snapshot.registry,
            service: SourceService::new(),
            ui: SourcesUiState {
                view: snapshot.view,
                ..SourcesUiState::default()
            },
            startup_pending: true,
            pending_updates: Vec::new(),
        }
    }

    /// Возвращает сохраняемый снимок источников.
    pub fn snapshot(&self) -> SourcesSnapshot {
        SourcesSnapshot {
            registry: self.registry.clone(),
            view: self.ui.view.clone(),
        }
    }

    /// Реестр сохранённых источников.
    pub fn registry(&self) -> &SourceRegistry {
        &self.registry
    }

    /// Изменение реестра через типизированные операции модели.
    pub fn registry_mut(&mut self) -> &mut SourceRegistry {
        &mut self.registry
    }

    /// Проверяет выполнение запроса для отображения индикатора.
    pub fn is_in_flight(&self, source_id: &str) -> bool {
        self.service.is_in_flight(source_id)
    }

    /// Открывает централизованное окно источников.
    pub fn open(&mut self) {
        self.ui.view.open = true;
    }

    /// Открывает окно для привязки значения к существующему показателю карты.
    pub fn open_for_binding(&mut self, binding: MetricBinding) {
        self.open();
        self.ui.awaiting_bindings_collapsed = false;
        self.ui.binding_search.clear();
        self.ui.pending_binding = Some(binding);
    }

    /// Начинает создание источника.
    pub fn add_source(&mut self) {
        self.ui.editor = Some(SourceDraft::new());
    }

    /// Начинает изменение выбранного источника.
    pub fn edit_source(&mut self, source_id: &str) {
        if let Some(source) = self.registry.get(source_id) {
            self.ui.editor = Some(SourceDraft::from_source(source));
        }
    }

    /// Проверяет соединение черновика в фоне.
    pub fn test_draft(&mut self) {
        let Some(draft) = self.ui.editor.as_mut() else {
            return;
        };
        if draft.config.url.trim().is_empty() {
            draft.error = Some("Укажите адрес источника".to_owned());
            return;
        }
        draft.error = None;
        draft.notice = None;
        draft.test_in_flight = self.service.fetch(draft.config.clone(), FetchPurpose::Test);
    }

    /// Сохраняет черновик и сразу запускает актуализацию всего источника.
    pub fn save_draft(&mut self) {
        let Some(draft) = self.ui.editor.take() else {
            return;
        };
        let source_id = draft.config.id.clone();
        if draft.is_new {
            self.registry.add_source(draft.config);
        } else {
            self.registry.update_source(draft.config);
        }
        self.ui.view.selected_source = Some(source_id.clone());
        self.ui.view.selected_metric = None;
        self.refresh_source(&source_id, false);
    }

    /// Обновляет все текущие значения источника или заново получает их список.
    pub fn refresh_source(&mut self, source_id: &str, discover: bool) {
        let Some(source) = self.registry.get(source_id).cloned() else {
            return;
        };
        if source.deleted || !source.enabled {
            return;
        }
        let purpose = if discover || source.metrics.is_empty() {
            FetchPurpose::Discover
        } else {
            FetchPurpose::Refresh
        };
        if self.service.fetch(source, purpose) {
            self.registry.mark_attempt(source_id);
        }
    }

    /// Добавляет привязку и сразу передаёт её последнее сохранённое значение.
    pub fn add_binding(&mut self, source_id: &str, metric_id: &str, binding: MetricBinding) {
        self.registry.add_binding(source_id, metric_id, binding);
        if let Some(source) = self.registry.get(source_id) {
            if source.enabled && !source.deleted {
                if let Some(metric) = source.metrics.iter().find(|metric| metric.id == metric_id) {
                    self.pending_updates.extend(
                        metric
                            .bindings
                            .iter()
                            .filter(|binding| {
                                !binding.object.is_empty() && !binding.entry.is_empty()
                            })
                            .map(|binding| BoundValueUpdate {
                                object: binding.object.clone(),
                                entry: binding.entry.clone(),
                                value: metric.value.clone(),
                            }),
                    );
                }
            }
        }
    }

    /// Обрабатывает ответы worker-ов и планирует периодические обновления.
    pub fn tick(&mut self) -> Vec<BoundValueUpdate> {
        let mut updates = std::mem::take(&mut self.pending_updates);
        for outcome in self.service.poll() {
            let is_draft_test = outcome.purpose() == FetchPurpose::Test
                && self
                    .ui
                    .editor
                    .as_ref()
                    .map(|draft| draft.config.id.as_str())
                    == Some(outcome.source_id());
            if outcome.purpose() == FetchPurpose::Test {
                if is_draft_test {
                    if let Some(draft) = self.ui.editor.as_mut() {
                        draft.apply_test_outcome(outcome);
                    }
                }
            } else {
                updates.extend(self.registry.apply_outcome(outcome));
            }
        }

        let refresh_all = std::mem::take(&mut self.startup_pending);
        let due: Vec<String> = self
            .registry
            .sources()
            .iter()
            .filter(|source| source.enabled && !source.deleted)
            .filter(|source| {
                refresh_all
                    || (source.refresh_mode == RefreshMode::Interval
                        && source
                            .last_attempt
                            .map(|last| {
                                chrono::Utc::now().signed_duration_since(last).num_seconds()
                                    >= source.refresh_interval_secs.max(1) as i64
                            })
                            .unwrap_or(true))
            })
            .map(|source| source.id.clone())
            .collect();
        for source_id in due {
            self.refresh_source(&source_id, false);
        }
        updates
    }
}

impl Default for SourcesState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sources::model::{FetchedMetric, MetricBinding, SourceConfig};
    use polygram_core::MetricValue;

    #[test]
    fn new_binding_immediately_receives_cached_value() {
        let mut state = SourcesState::new();
        state.startup_pending = false;
        let mut source = SourceConfig::new();
        source.apply_fetch(
            &[FetchedMetric {
                path: "$.subscribers".to_owned(),
                name: "subscribers".to_owned(),
                value: serde_json::json!(42),
            }],
            true,
            chrono::Utc::now(),
        );
        let source_id = source.id.clone();
        let metric_id = source.metrics[0].id.clone();
        state.registry.add_source(source);
        state.add_binding(
            &source_id,
            &metric_id,
            MetricBinding {
                object: "process".to_owned(),
                entry: "subscribers".to_owned(),
            },
        );
        let updates = state.tick();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].value, MetricValue::Number(42.0));
    }
}

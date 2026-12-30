//! Универсальные подключения API: реестр, фоновая синхронизация и окна настройки.

mod buffer;
pub mod catalog;
pub mod editor;
pub mod finder;
pub mod model;
mod oauth;
pub mod service;
pub mod window;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};

use self::catalog::Service;
use self::editor::SourceDraft;
use self::model::{BoundValueUpdate, FetchPurpose, MetricBinding, RefreshMode, SourceRegistry};
use self::oauth::{GoogleAnalyticsProperty, OAuthEvent};
use self::service::SourceService;
use self::window::Step;

mod drafts;
mod google;

/// Прежние версии требуют эти поля в файле карты; само окно после запуска закрыто.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SourcesView {
    open: bool,
    search: String,
    selected_source: Option<String>,
    selected_metric: Option<String>,
}

/// Сохраняемое состояние подсистемы источников.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourcesSnapshot {
    pub registry: SourceRegistry,
    #[serde(default)]
    pub view: SourcesView,
}

/// Состояние окна «Подключения».
#[derive(Default)]
pub struct SourcesUiState {
    /// Пусто — окно закрыто.
    pub window: Option<Step>,
    pub editor: Option<SourceDraft>,
    /// Название сервиса, которое человек пишет сам.
    pub wanted: String,
    pub finder: Option<finder::Finder>,
    /// Найденный способ ждёт, когда человек откроет окно.
    pub ready: Option<SourceDraft>,
    /// Показатель карты, для которого выбирают значение.
    pub pending_binding: Option<MetricBinding>,
    /// Процесс, в котором показывать выбранные значения.
    pub process: Option<String>,
    pub search: String,
    pub error: Option<String>,
}

/// Непостоянный результат авторизации Google для агента и окна источников.
#[derive(Clone, Debug, Default)]
pub(super) struct OAuthAuthorizationStatus {
    pub(super) pending: bool,
    pub(super) authorized: bool,
    pub(super) properties_pending: bool,
    pub(super) error: Option<String>,
    pub(super) properties: Vec<GoogleAnalyticsProperty>,
    pub(super) property_error: Option<String>,
}

/// Подсистема источников объединяет сохраняемые данные, worker-ы и состояние окон.
pub struct SourcesState {
    registry: SourceRegistry,
    service: SourceService,
    oauth_receivers: HashMap<String, Receiver<OAuthEvent>>,
    oauth_status: HashMap<String, OAuthAuthorizationStatus>,
    pending_browser_url: Option<String>,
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
            oauth_receivers: HashMap::new(),
            oauth_status: HashMap::new(),
            pending_browser_url: None,
            ui: SourcesUiState::default(),
            startup_pending: true,
            pending_updates: Vec::new(),
        }
    }

    /// Восстанавливает реестр и вид окна; сетевые запросы начинаются заново.
    pub fn from_snapshot(mut snapshot: SourcesSnapshot) -> Self {
        snapshot.registry.migrate_legacy_secrets();
        Self {
            registry: snapshot.registry,
            service: SourceService::new(),
            oauth_receivers: HashMap::new(),
            oauth_status: HashMap::new(),
            pending_browser_url: None,
            ui: SourcesUiState::default(),
            startup_pending: true,
            pending_updates: Vec::new(),
        }
    }

    /// Возвращает сохраняемый снимок источников.
    pub fn snapshot(&self) -> SourcesSnapshot {
        SourcesSnapshot {
            registry: self.registry.clone(),
            view: SourcesView::default(),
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

    /// Открывает окно: список или, если подключений ещё нет, выбор сервиса.
    pub fn open(&mut self) {
        self.ui.window = Some(if self.registry.sources().is_empty() {
            Step::New
        } else {
            Step::List
        });
    }

    /// Открывает окно для привязки значения к существующему показателю карты.
    pub fn open_for_binding(&mut self, binding: MetricBinding) {
        self.open();
        self.ui.pending_binding = Some(binding);
    }

    /// Начинает изменение выбранного источника.
    pub fn edit_source(&mut self, source_id: &str) {
        if let Some(source) = self.registry.get(source_id) {
            self.ui.editor = Some(SourceDraft::from_source(source));
        }
    }

    /// Обновляет все текущие значения источника или заново получает их список.
    pub fn refresh_source(&mut self, source_id: &str, discover: bool) {
        let Some(source) = self.registry.get(source_id).cloned() else {
            return;
        };
        if source.deleted || !source.enabled {
            return;
        }
        if source.auth_mode == model::AuthMode::OAuth2Refresh
            && source.auth_secret_ref.is_empty()
            && source.auth_token.trim().is_empty()
        {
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

    /// Новый ключ сразу пробуют все подключения, которые им пользуются.
    pub(crate) fn key_replaced(&mut self, reference: &str) {
        let users: Vec<String> = self
            .registry
            .sources()
            .iter()
            .filter(|source| source.auth_secret_ref == reference)
            .map(|source| source.id.clone())
            .collect();
        for id in users {
            self.refresh_source(&id, false);
        }
    }

    /// Показатели карты, значения которых давно не обновлялись.
    pub(crate) fn stale_bindings(&self) -> impl Iterator<Item = &MetricBinding> {
        let now = chrono::Utc::now();
        self.registry
            .sources()
            .iter()
            .filter(move |source| source.stale(now))
            .flat_map(|source| &source.metrics)
            .flat_map(|metric| &metric.bindings)
    }

    /// Убирает прежний источник показателя: два сервиса перебивали бы друг друга.
    pub(super) fn unbind(&mut self, binding: &MetricBinding) {
        let bound: Vec<_> = self
            .registry
            .sources()
            .iter()
            .flat_map(|source| source.metrics.iter().map(move |metric| (source, metric)))
            .filter(|(_, metric)| metric.bindings.contains(binding))
            .map(|(source, metric)| (source.id.clone(), metric.id.clone()))
            .collect();
        for (source, metric) in bound {
            self.registry.remove_binding(&source, &metric, binding);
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
                                source: source_id.to_owned(),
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
    pub fn tick(&mut self, only_with_key: bool) -> Vec<BoundValueUpdate> {
        let mut updates = std::mem::take(&mut self.pending_updates);
        self.poll_oauth_authorizations();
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
            .filter(|source| !only_with_key || source.auth_mode != model::AuthMode::None)
            .filter(|source| {
                source.auth_mode != model::AuthMode::OAuth2Refresh
                    || !source.auth_secret_ref.is_empty()
                    || !source.auth_token.trim().is_empty()
            })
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
                ..Default::default()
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
        let updates = state.tick(false);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].value, MetricValue::Number(42.0));
    }

    #[test]
    fn test_draft_waits_for_google_authorization_to_finish() {
        let mut state = SourcesState::new();
        let mut draft = SourceDraft::new(SourceConfig::new());
        draft.oauth_authorization_in_flight = true;
        state.ui.editor = Some(draft);

        state.test_draft();

        let draft = state.ui.editor.as_ref().expect("source draft");
        assert_eq!(
            draft.error.as_deref(),
            Some("Дождитесь завершения авторизации Google.")
        );
        assert!(!draft.test_in_flight);
    }

    #[test]
    fn oauth_property_result_completes_after_authorization() {
        let mut state = SourcesState::new();
        let source_id = "ga4".to_owned();
        state.oauth_status.insert(
            source_id.clone(),
            OAuthAuthorizationStatus {
                authorized: true,
                properties_pending: true,
                ..OAuthAuthorizationStatus::default()
            },
        );
        let (sender, receiver) = std::sync::mpsc::channel();
        state.oauth_receivers.insert(source_id.clone(), receiver);
        sender
            .send(OAuthEvent::Properties(Ok(Vec::new())))
            .expect("send property result");

        state.poll_oauth_authorizations();

        let status = state
            .oauth_authorization_status(&source_id)
            .expect("authorization status");
        assert!(status.authorized);
        assert!(!status.properties_pending);
        assert!(status.property_error.is_none());
    }
}

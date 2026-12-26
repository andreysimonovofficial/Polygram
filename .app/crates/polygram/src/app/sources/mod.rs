//! Универсальные подключения API: реестр, фоновая синхронизация и окна настройки.

pub mod binding_targets;
pub mod editor;
pub mod editor_window;
pub mod metric_detail;
pub mod model;
mod oauth;
pub mod service;
pub mod window;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};

use self::editor::SourceDraft;
use self::model::{BoundValueUpdate, FetchPurpose, MetricBinding, RefreshMode, SourceRegistry};
use self::oauth::{GoogleAnalyticsProperty, OAuthEvent};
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

    /// Запускает Google consent в системном браузере для черновика или сохранённого источника.
    pub(super) fn start_google_authorization(&mut self, source_id: &str) -> Result<(), String> {
        if !self.oauth_receivers.is_empty() {
            return Err("Сначала завершите уже запущенную Google-авторизацию.".to_owned());
        }
        let config = self
            .ui
            .editor
            .as_ref()
            .filter(|draft| draft.config.id == source_id)
            .map(|draft| draft.config.clone())
            .or_else(|| self.registry.get(source_id).cloned())
            .ok_or_else(|| "Источник или черновик подключения не найден.".to_owned())?;
        if config.auth_mode != model::AuthMode::OAuth2Refresh {
            return Err("Для Google-авторизации выберите OAuth 2.0.".to_owned());
        }
        let scope = if config.oauth_scope.trim().is_empty() {
            oauth::DEFAULT_ANALYTICS_SCOPE
        } else {
            config.oauth_scope.trim()
        };
        let client_secret = if config.auth_secret_ref.is_empty() {
            None
        } else {
            let stored_secret =
                crate::app::voice::key_store::load_source_secret(&config.auth_secret_ref)?;
            oauth::client_secret_from_stored_secret(&stored_secret)
        };
        let (url, receiver) =
            oauth::begin_authorization(&config.oauth_client_id, scope, client_secret)?;
        self.oauth_receivers.insert(source_id.to_owned(), receiver);
        self.oauth_status.insert(
            source_id.to_owned(),
            OAuthAuthorizationStatus {
                pending: true,
                properties_pending: false,
                ..OAuthAuthorizationStatus::default()
            },
        );
        self.pending_browser_url = Some(url);
        self.ui.view.open = true;
        self.ui.view.selected_source = Some(source_id.to_owned());
        if let Some(draft) = self
            .ui
            .editor
            .as_mut()
            .filter(|draft| draft.config.id == source_id)
        {
            draft.oauth_authorization_in_flight = true;
            draft.error = None;
            draft.notice = Some("Ожидаем подтверждение Google в браузере (до 5 минут).".to_owned());
        }
        Ok(())
    }

    /// Извлекает адрес, который нужно открыть в системном браузере.
    pub(super) fn take_pending_browser_url(&mut self) -> Option<String> {
        self.pending_browser_url.take()
    }

    /// Возвращает текущий результат Google-авторизации без доступа к токенам.
    pub(super) fn oauth_authorization_status(
        &self,
        source_id: &str,
    ) -> Option<&OAuthAuthorizationStatus> {
        self.oauth_status.get(source_id)
    }

    fn poll_oauth_authorizations(&mut self) {
        let mut events = Vec::new();
        let mut disconnected = Vec::new();
        for (source_id, receiver) in &self.oauth_receivers {
            loop {
                match receiver.try_recv() {
                    Ok(event) => {
                        let terminal =
                            matches!(&event, OAuthEvent::Properties(_) | OAuthEvent::Failure(_));
                        events.push((source_id.clone(), event));
                        if terminal {
                            break;
                        }
                    }
                    Err(TryRecvError::Disconnected) => {
                        disconnected.push(source_id.clone());
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                }
            }
        }
        for (source_id, event) in events {
            match event {
                OAuthEvent::Authorized {
                    refresh_token,
                    client_secret,
                } => {
                    if let Err(error) =
                        self.store_oauth_refresh_token(&source_id, &refresh_token, client_secret)
                    {
                        self.oauth_receivers.remove(&source_id);
                        self.set_oauth_error(&source_id, error);
                    }
                }
                OAuthEvent::Properties(result) => {
                    self.oauth_receivers.remove(&source_id);
                    let (properties, property_error) = match result {
                        Ok(properties) => (properties, None),
                        Err(error) => (Vec::new(), Some(error)),
                    };
                    if let Some(status) = self.oauth_status.get_mut(&source_id) {
                        status.properties_pending = false;
                        status.properties = properties;
                        status.property_error = property_error;
                    }
                    if let Some(draft) = self
                        .ui
                        .editor
                        .as_mut()
                        .filter(|draft| draft.config.id == source_id)
                    {
                        if let Some(error) = self
                            .oauth_status
                            .get(&source_id)
                            .and_then(|status| status.property_error.as_ref())
                        {
                            draft.notice = None;
                            draft.error = Some(format!(
                                "Google подключён, но ресурсы GA4 не найдены: {error}"
                            ));
                        } else {
                            draft.error = None;
                            draft.notice =
                                Some("Google подключён; выберите ресурс GA4.".to_owned());
                        }
                    }
                }
                OAuthEvent::Failure(error) => {
                    self.oauth_receivers.remove(&source_id);
                    self.set_oauth_error(&source_id, error);
                }
            }
        }
        for source_id in disconnected {
            if self.oauth_receivers.remove(&source_id).is_some() {
                let authorized = self
                    .oauth_status
                    .get(&source_id)
                    .is_some_and(|status| status.authorized);
                if authorized {
                    if let Some(status) = self.oauth_status.get_mut(&source_id) {
                        status.properties_pending = false;
                        status.property_error =
                            Some("Не удалось завершить поиск ресурсов GA4.".to_owned());
                    }
                } else {
                    self.set_oauth_error(
                        &source_id,
                        "Google OAuth callback завершился неожиданно.".to_owned(),
                    );
                }
            }
        }
    }

    fn set_oauth_error(&mut self, source_id: &str, error: String) {
        if let Some(draft) = self
            .ui
            .editor
            .as_mut()
            .filter(|draft| draft.config.id == source_id)
        {
            draft.oauth_authorization_in_flight = false;
            draft.notice = None;
            draft.error = Some(error.clone());
        }
        self.oauth_status.insert(
            source_id.to_owned(),
            OAuthAuthorizationStatus {
                error: Some(error),
                ..OAuthAuthorizationStatus::default()
            },
        );
    }

    fn store_oauth_refresh_token(
        &mut self,
        source_id: &str,
        refresh_token: &str,
        client_secret: Option<String>,
    ) -> Result<(), String> {
        let draft_ref = self
            .ui
            .editor
            .as_ref()
            .filter(|draft| draft.config.id == source_id)
            .map(|draft| draft.config.auth_secret_ref.clone());
        let source_ref = self
            .registry
            .get(source_id)
            .map(|source| source.auth_secret_ref.clone());
        if draft_ref.is_none() && source_ref.is_none() {
            return Err("Источник был закрыт до завершения авторизации.".to_owned());
        }
        let secret_ref = draft_ref
            .or(source_ref)
            .filter(|reference| !reference.is_empty())
            .unwrap_or_else(|| format!("source:{source_id}"));
        let secret = serde_json::json!({
            "client_secret": client_secret,
            "refresh_token": refresh_token,
        })
        .to_string();
        crate::app::voice::key_store::save_source_secret(&secret_ref, &secret)?;
        if let Some(draft) = self
            .ui
            .editor
            .as_mut()
            .filter(|draft| draft.config.id == source_id)
        {
            draft.config.auth_secret_ref = secret_ref.clone();
            draft.config.auth_token.clear();
            draft.oauth_authorization_in_flight = false;
            draft.error = None;
            draft.notice = Some("Google подключён; ищем ресурсы GA4.".to_owned());
        }
        if let Some(mut source) = self.registry.get(source_id).cloned() {
            source.auth_secret_ref = secret_ref;
            source.auth_token.clear();
            self.registry.update_source(source);
        }
        let status = self.oauth_status.entry(source_id.to_owned()).or_default();
        status.pending = false;
        status.authorized = true;
        status.properties_pending = true;
        status.error = None;
        Ok(())
    }

    /// Проверяет соединение черновика в фоне.
    pub fn test_draft(&mut self) {
        let Some(draft) = self.ui.editor.as_mut() else {
            return;
        };
        if draft.oauth_authorization_in_flight {
            draft.error = Some("Дождитесь завершения авторизации Google.".to_owned());
            return;
        }
        if draft.config.url.trim().is_empty() {
            draft.error = Some("Укажите адрес источника".to_owned());
            return;
        }
        if draft.config.auth_mode == model::AuthMode::OAuth2Refresh
            && draft.config.oauth_client_id.trim().is_empty()
        {
            draft.error = Some("Укажите OAuth client ID".to_owned());
            return;
        }
        if draft.config.auth_mode == model::AuthMode::OAuth2Refresh
            && draft.config.auth_secret_ref.is_empty()
            && draft.config.auth_token.trim().is_empty()
        {
            draft.error = Some("Сначала войдите через Google.".to_owned());
            return;
        }
        if model::url_contains_secret_query(&draft.config.url) {
            draft.error = Some(
                "Уберите секрет из URL и используйте поле авторизации: значение будет замаскировано и сохранено отдельно."
                    .to_owned(),
            );
            return;
        }
        draft.error = None;
        draft.notice = None;
        draft.test_in_flight = self.service.fetch(draft.config.clone(), FetchPurpose::Test);
    }

    /// Сохраняет черновик и сразу запускает актуализацию всего источника.
    pub fn save_draft(&mut self) -> Result<(), String> {
        let Some(mut draft) = self.ui.editor.take() else {
            return Ok(());
        };
        if model::url_contains_secret_query(&draft.config.url) {
            self.ui.editor = Some(draft);
            return Err(
                "Уберите секрет из URL и используйте отдельное поле авторизации.".to_owned(),
            );
        }
        if draft.config.auth_mode == model::AuthMode::OAuth2Refresh
            && draft.config.oauth_client_id.trim().is_empty()
        {
            self.ui.editor = Some(draft);
            return Err("Укажите OAuth client ID.".to_owned());
        }
        if !draft.config.auth_token.trim().is_empty() {
            let secret_ref = if draft.config.auth_secret_ref.is_empty() {
                format!("source:{}", draft.config.id)
            } else {
                draft.config.auth_secret_ref.clone()
            };
            if let Err(error) = crate::app::voice::key_store::save_source_secret(
                &secret_ref,
                &draft.config.auth_token,
            ) {
                self.ui.editor = Some(draft);
                return Err(error);
            }
            draft.config.auth_secret_ref = secret_ref;
            draft.config.auth_token.clear();
        }
        if draft.config.auth_mode != model::AuthMode::None
            && draft.config.auth_secret_ref.is_empty()
        {
            self.ui.editor = Some(draft);
            return Err("Введите секрет в поле авторизации.".to_owned());
        }
        let source_id = draft.config.id.clone();
        if draft.is_new {
            self.registry.add_source(draft.config);
        } else {
            self.registry.update_source(draft.config);
        }
        self.ui.view.selected_source = Some(source_id.clone());
        self.ui.view.selected_metric = None;
        self.refresh_source(&source_id, false);
        Ok(())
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
        let mut draft = SourceDraft::new();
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

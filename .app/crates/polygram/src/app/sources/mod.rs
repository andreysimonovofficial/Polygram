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
use self::window::Step;
use self::model::{BoundValueUpdate, FetchPurpose, MetricBinding, RefreshMode, SourceRegistry};
use self::oauth::{GoogleAnalyticsProperty, OAuthEvent};
use self::service::SourceService;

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
        self.ui.window = Some(if self.registry.sources().is_empty() { Step::New } else { Step::List });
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
        if let Some(draft) = self
            .ui
            .editor
            .as_mut()
            .filter(|draft| draft.config.id == source_id)
        {
            draft.oauth_authorization_in_flight = true;
            draft.error = None;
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
                            draft.error = Some(format!("Вход выполнен, но сайты Google Analytics не найдены: {error}"));
                        } else {
                            draft.error = None;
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

    /// Подключает черновик: проверяет поля и спрашивает сервис.
    pub(super) fn connect_draft(&mut self) {
        let Some(draft) = &mut self.ui.editor else { return };
        let config = &mut draft.config;
        if Service::of(config) == Service::YouTube {
            match catalog::youtube_url(&draft.channel) {
                Some(url) => config.url = url,
                None => {
                    draft.error = Some("Напишите имя канала, например @polygram, или вставьте ссылку на него.".to_owned());
                    return;
                }
            }
        }
        if let Some(found) = &draft.found {
            match found.address() {
                Ok(url) => config.url = url,
                Err(error) => {
                    draft.error = Some(error);
                    return;
                }
            }
        }
        config.url = config.url.trim().to_owned();
        // Ключ из ссылки уходит в защищённое хранилище, а не в файл карты.
        if let Some((url, name, key)) = model::split_url_secret(&config.url) {
            config.url = url;
            config.auth_mode = model::AuthMode::Query;
            config.auth_query = name;
            config.auth_token = key;
        }
        let host = config.url.strip_prefix("https://").or_else(|| config.url.strip_prefix("http://"));
        let host = host.and_then(|rest| rest.split(['/', '?']).next()).unwrap_or_default().to_owned();
        if host.is_empty() {
            draft.error = Some("Вставьте ссылку, которая начинается с https://".to_owned());
            return;
        }
        if config.name.trim().is_empty() {
            config.name = host;
        }
        if config.auth_mode != model::AuthMode::None && config.auth_token.trim().is_empty() && config.auth_secret_ref.is_empty() {
            draft.error = Some("Вставьте ключ.".to_owned());
            return;
        }
        config.auth_token = config.auth_token.trim().to_owned();
        self.test_draft();
    }

    /// Программа Google, данные которой уже вводили: второй раз их не спрашиваем.
    pub(super) fn google_client(&self) -> Option<&model::SourceConfig> {
        self.registry
            .sources()
            .iter()
            .find(|source| !source.oauth_client_id.trim().is_empty() && !source.auth_secret_ref.is_empty())
    }

    /// Открывает вход Google для черновика.
    pub(super) fn login_google(&mut self) {
        let known = self.google_client().map(|source| (source.oauth_client_id.clone(), source.auth_secret_ref.clone()));
        let Some(draft) = &mut self.ui.editor else { return };
        let mut secret = Some(std::mem::take(&mut draft.oauth_client_secret_input)).filter(|text| !text.trim().is_empty());
        if draft.config.oauth_client_id.trim().is_empty() {
            let Some((client, reference)) = known else {
                draft.error = Some("Вставьте Client ID из Google Cloud.".to_owned());
                return;
            };
            draft.config.oauth_client_id = client;
            secret = crate::app::voice::key_store::load_source_secret(&reference)
                .ok()
                .and_then(|stored| oauth::client_secret_from_stored_secret(&stored));
        }
        let id = draft.config.id.clone();
        let saved = match secret {
            Some(secret) => {
                let reference = format!("source:{id}");
                let secret = serde_json::json!({ "client_secret": secret.trim() }).to_string();
                crate::app::voice::key_store::save_source_secret(&reference, &secret).map(|()| draft.config.auth_secret_ref = reference)
            }
            None => Ok(()),
        };
        draft.google_pending = true;
        if let Err(error) = saved.and_then(|()| self.start_google_authorization(&id)) {
            self.set_oauth_error(&id, error);
        }
    }

    /// После входа выбирает единственный сайт сам или ждёт выбора человека.
    pub(super) fn continue_google(&mut self) {
        let Some(draft) = self.ui.editor.as_mut().filter(|draft| draft.google_pending) else { return };
        let Some(status) = self.oauth_status.get(&draft.config.id) else { return };
        if !status.authorized || status.properties_pending {
            return;
        }
        draft.google_pending = false;
        if !draft.config.url.trim().is_empty() {
            self.test_draft();
        } else if let [only] = status.properties.as_slice() {
            let id = only.property_id.clone();
            self.choose_property(&id);
        }
    }

    pub(super) fn choose_property(&mut self, id: &str) {
        let Some(draft) = &mut self.ui.editor else { return };
        draft.config.url = format!("https://analyticsdata.googleapis.com/v1beta/properties/{id}:runReport");
        draft.config.method = model::HttpMethod::Post;
        if draft.config.body.trim().is_empty() {
            draft.config.body = catalog::analytics_body();
        }
        self.test_draft();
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
        draft.tested = false;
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
            if draft.config.auth_mode != model::AuthMode::OAuth2Refresh {
                self.registry.name_key(&secret_ref, Service::of(&draft.config));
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
        if draft.is_new {
            self.registry.add_source(draft.config);
        } else {
            // Пока сервис отвечал, показатели могли привязать к карте с другого места.
            if let Some(current) = self.registry.get(&draft.config.id) {
                for metric in &mut draft.config.metrics {
                    if let Some(own) = current.metrics.iter().find(|own| own.id == metric.id) {
                        metric.bindings.clone_from(&own.bindings);
                    }
                }
            }
            self.registry.update_source(draft.config);
        }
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

    /// Новый ключ сразу пробуют все подключения, которые им пользуются.
    pub(crate) fn key_replaced(&mut self, reference: &str) {
        let users: Vec<String> =
            self.registry.sources().iter().filter(|source| source.auth_secret_ref == reference).map(|source| source.id.clone()).collect();
        for id in users {
            self.refresh_source(&id, false);
        }
    }

    /// Показатели карты, значения которых давно не обновлялись.
    pub(crate) fn stale_bindings(&self) -> impl Iterator<Item = &MetricBinding> {
        let now = chrono::Utc::now();
        self.registry.sources().iter().filter(move |source| source.stale(now)).flat_map(|source| &source.metrics).flat_map(|metric| &metric.bindings)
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

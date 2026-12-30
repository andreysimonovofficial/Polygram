//! Вход в Google и выбор ресурса.

use super::*;

impl SourcesState {
    /// Запускает Google consent в системном браузере для черновика или сохранённого источника.
    pub(in super::super) fn start_google_authorization(
        &mut self,
        source_id: &str,
    ) -> Result<(), String> {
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
    pub(in super::super) fn take_pending_browser_url(&mut self) -> Option<String> {
        self.pending_browser_url.take()
    }

    /// Возвращает текущий результат Google-авторизации без доступа к токенам.
    pub(in super::super) fn oauth_authorization_status(
        &self,
        source_id: &str,
    ) -> Option<&OAuthAuthorizationStatus> {
        self.oauth_status.get(source_id)
    }

    pub(super) fn poll_oauth_authorizations(&mut self) {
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
                            draft.error = Some(format!(
                                "Вход выполнен, но сайты Google Analytics не найдены: {error}"
                            ));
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

    pub(super) fn set_oauth_error(&mut self, source_id: &str, error: String) {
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

    pub(super) fn store_oauth_refresh_token(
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

    /// Программа Google, данные которой уже вводили: второй раз их не спрашиваем.
    pub(in super::super) fn google_client(&self) -> Option<&model::SourceConfig> {
        self.registry.sources().iter().find(|source| {
            !source.oauth_client_id.trim().is_empty() && !source.auth_secret_ref.is_empty()
        })
    }

    /// Открывает вход Google для черновика.
    pub(in super::super) fn login_google(&mut self) {
        let known = self.google_client().map(|source| {
            (
                source.oauth_client_id.clone(),
                source.auth_secret_ref.clone(),
            )
        });
        let Some(draft) = &mut self.ui.editor else {
            return;
        };
        let mut secret = Some(std::mem::take(&mut draft.oauth_client_secret_input))
            .filter(|text| !text.trim().is_empty());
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
                crate::app::voice::key_store::save_source_secret(&reference, &secret)
                    .map(|()| draft.config.auth_secret_ref = reference)
            }
            None => Ok(()),
        };
        draft.google_pending = true;
        if let Err(error) = saved.and_then(|()| self.start_google_authorization(&id)) {
            self.set_oauth_error(&id, error);
        }
    }

    /// После входа выбирает единственный сайт сам или ждёт выбора человека.
    pub(in super::super) fn continue_google(&mut self) {
        let Some(draft) = self.ui.editor.as_mut().filter(|draft| draft.google_pending) else {
            return;
        };
        let Some(status) = self.oauth_status.get(&draft.config.id) else {
            return;
        };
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

    pub(in super::super) fn choose_property(&mut self, id: &str) {
        let Some(draft) = &mut self.ui.editor else {
            return;
        };
        draft.config.url =
            format!("https://analyticsdata.googleapis.com/v1beta/properties/{id}:runReport");
        draft.config.method = model::HttpMethod::Post;
        if draft.config.body.trim().is_empty() {
            draft.config.body = catalog::analytics_body();
        }
        self.test_draft();
    }
}

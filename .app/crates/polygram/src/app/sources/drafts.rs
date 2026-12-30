//! Черновик подключения: проверка и сохранение.

use super::*;

impl SourcesState {
    /// Подключает черновик: проверяет поля и спрашивает сервис.
    pub(in super::super) fn connect_draft(&mut self) {
        let Some(draft) = &mut self.ui.editor else {
            return;
        };
        let config = &mut draft.config;
        if Service::of(config) == Service::YouTube {
            match catalog::youtube_url(&draft.channel) {
                Some(url) => config.url = url,
                None => {
                    draft.error = Some(
                        "Напишите имя канала, например @polygram, или вставьте ссылку на него."
                            .to_owned(),
                    );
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
        let host = config
            .url
            .strip_prefix("https://")
            .or_else(|| config.url.strip_prefix("http://"));
        let host = host
            .and_then(|rest| rest.split(['/', '?']).next())
            .unwrap_or_default()
            .to_owned();
        if host.is_empty() {
            draft.error = Some("Вставьте ссылку, которая начинается с https://".to_owned());
            return;
        }
        if config.name.trim().is_empty() {
            config.name = host;
        }
        if config.auth_mode != model::AuthMode::None
            && config.auth_token.trim().is_empty()
            && config.auth_secret_ref.is_empty()
        {
            draft.error = Some("Вставьте ключ.".to_owned());
            return;
        }
        config.auth_token = config.auth_token.trim().to_owned();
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
                self.registry
                    .name_key(&secret_ref, Service::of(&draft.config));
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
}

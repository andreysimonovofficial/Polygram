//! Черновик добавления или изменения источника и результат проверки соединения.

use super::model::{AuthMode, FetchOutcome, SourceConfig};

/// Редактируемая копия настроек; сохранённый источник не меняется до ответа сервиса.
pub struct SourceDraft {
    pub config: SourceConfig,
    pub is_new: bool,
    /// Канал YouTube, как его написал человек.
    pub channel: String,
    pub test_in_flight: bool,
    /// Сервис ответил: можно сохранять.
    pub tested: bool,
    pub error: Option<String>,
    pub oauth_authorization_in_flight: bool,
    /// Вход в Google начат из этого черновика и ещё не продолжен.
    pub google_pending: bool,
    pub oauth_client_secret_input: String,
    /// Способ, который нашла Поли.
    pub found: Option<super::finder::Found>,
}

impl SourceDraft {
    pub fn new(config: SourceConfig) -> Self {
        Self {
            config,
            is_new: true,
            channel: String::new(),
            test_in_flight: false,
            tested: false,
            error: None,
            oauth_authorization_in_flight: false,
            google_pending: false,
            oauth_client_secret_input: String::new(),
            found: None,
        }
    }

    pub fn from_source(source: &SourceConfig) -> Self {
        let channel = ["forHandle=", "&id="]
            .iter()
            .find_map(|key| source.url.split_once(key))
            .map(|(_, name)| name);
        Self {
            is_new: false,
            channel: channel
                .and_then(|name| name.split('&').next())
                .unwrap_or_default()
                .to_owned(),
            ..Self::new(source.clone())
        }
    }

    /// Применяет ответ сервиса к черновику.
    pub fn apply_test_outcome(&mut self, outcome: FetchOutcome) {
        self.test_in_flight = false;
        match outcome {
            FetchOutcome::Success { metrics, .. } => {
                self.config.apply_fetch(&metrics, true, chrono::Utc::now());
                self.config.last_attempt = self.config.last_sync;
                self.error = None;
                self.tested = true;
            }
            FetchOutcome::Failure { error, .. } => {
                let closed = error.contains("HTTP 401") || error.contains("HTTP 403");
                self.error = Some(if closed && self.config.auth_mode == AuthMode::None {
                    self.config.auth_mode = AuthMode::Bearer;
                    "Сервис просит ключ. Вставьте его и подключите ещё раз.".to_owned()
                } else {
                    error
                });
            }
        }
    }
}

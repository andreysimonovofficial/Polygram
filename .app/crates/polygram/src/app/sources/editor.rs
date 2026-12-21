//! Черновик добавления или изменения источника и результат проверки соединения.

use super::model::{FetchOutcome, SourceConfig};

/// Редактируемая копия настроек; сохранённый источник не меняется до подтверждения.
pub struct SourceDraft {
    pub config: SourceConfig,
    pub is_new: bool,
    pub test_in_flight: bool,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub oauth_authorization_in_flight: bool,
    pub oauth_property_choice: Option<String>,
    pub oauth_client_secret_input: String,
}

impl SourceDraft {
    /// Создаёт черновик нового универсального источника.
    pub fn new() -> Self {
        Self {
            config: SourceConfig::new(),
            is_new: true,
            test_in_flight: false,
            notice: None,
            error: None,
            oauth_authorization_in_flight: false,
            oauth_property_choice: None,
            oauth_client_secret_input: String::new(),
        }
    }

    /// Создаёт черновик изменения существующего источника.
    pub fn from_source(source: &SourceConfig) -> Self {
        Self {
            config: source.clone(),
            is_new: false,
            test_in_flight: false,
            notice: None,
            error: None,
            oauth_authorization_in_flight: false,
            oauth_property_choice: None,
            oauth_client_secret_input: String::new(),
        }
    }

    /// Применяет ответ на проверку соединения к черновику.
    pub fn apply_test_outcome(&mut self, outcome: FetchOutcome) {
        self.test_in_flight = false;
        match outcome {
            FetchOutcome::Success { metrics, .. } => {
                let count = metrics.len();
                self.config.apply_fetch(&metrics, true, chrono::Utc::now());
                self.error = self.config.last_error.clone();
                self.notice = Some(format!("Соединение успешно: найдено показателей — {count}"));
            }
            FetchOutcome::Failure { error, .. } => {
                self.error = Some(error);
                self.notice = None;
            }
        }
    }
}

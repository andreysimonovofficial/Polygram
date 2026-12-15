//! Хранение Gemini API key в системном менеджере учётных данных.
//!
//! Секрет никогда не записывается в рабочее пространство, JSON статуса или журнал.

/// Источник ключа, видимый пользователю без раскрытия секрета.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GeminiKeyOrigin {
    #[default]
    None,
    CredentialManager,
    Environment,
}

/// Загруженный секрет и его происхождение.
pub struct LoadedGeminiKey {
    pub secret: String,
    pub origin: GeminiKeyOrigin,
}

/// Сначала читает системное хранилище, затем совместимые переменные среды.
pub fn load() -> LoadedGeminiKey {
    #[cfg(windows)]
    if let Ok(entry) = entry() {
        if let Ok(secret) = entry.get_password() {
            if !secret.trim().is_empty() {
                return LoadedGeminiKey {
                    secret,
                    origin: GeminiKeyOrigin::CredentialManager,
                };
            }
        }
    }
    for variable in ["GEMINI_API_KEY", "GOOGLE_API_KEY"] {
        if let Ok(secret) = std::env::var(variable) {
            if !secret.trim().is_empty() {
                return LoadedGeminiKey {
                    secret,
                    origin: GeminiKeyOrigin::Environment,
                };
            }
        }
    }
    LoadedGeminiKey::default()
}

/// Сохранить новый ключ в Диспетчере учётных данных Windows.
pub fn save(secret: &str) -> Result<(), String> {
    if secret.trim().is_empty() {
        return Err("Введите ключ Gemini API".to_owned());
    }
    #[cfg(windows)]
    {
        entry()?
            .set_password(secret.trim())
            .map_err(|error| format!("Не удалось сохранить ключ: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = secret;
        Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
    }
}

/// Удалить сохранённый ключ; отсутствующая запись не считается ошибкой.
pub fn delete() -> Result<(), String> {
    #[cfg(windows)]
    {
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("Не удалось удалить ключ: {error}")),
        }
    }
    #[cfg(not(windows))]
    {
        Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
    }
}

#[cfg(windows)]
fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new("Polygram", "GEMINI_API_KEY")
        .map_err(|error| format!("Диспетчер учётных данных недоступен: {error}"))
}

impl super::VoiceState {
    /// Сохранить введённый ключ только в системном менеджере учётных данных.
    pub(super) fn save_gemini_key(&mut self) {
        let secret = self.key_input.trim().to_owned();
        match save(&secret) {
            Ok(()) => {
                self.gemini_key = secret;
                self.key_origin = GeminiKeyOrigin::CredentialManager;
                self.key_input.clear();
                self.key_notice = "Ключ сохранён в Диспетчере учётных данных Windows.".to_owned();
                self.status.error.clear();
                self.models.reset();
            }
            Err(error) => self.key_notice = error,
        }
    }

    /// Удалить сохранённый ключ и запретить облачный запуск до нового ввода.
    pub(super) fn delete_gemini_key(&mut self) {
        match delete() {
            Ok(()) => {
                self.gemini_key.clear();
                self.key_origin = GeminiKeyOrigin::None;
                self.key_input.clear();
                self.key_notice = "Сохранённый ключ удалён.".to_owned();
                self.models.reset();
            }
            Err(error) => self.key_notice = error,
        }
    }
}

impl Default for LoadedGeminiKey {
    fn default() -> Self {
        Self {
            secret: String::new(),
            origin: GeminiKeyOrigin::None,
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn windows_credential_roundtrip_uses_isolated_test_entry() {
        let entry = keyring::Entry::new("Polygram-KeyStore-Test", "GEMINI_API_KEY")
            .expect("create isolated credential entry");
        let _ = entry.delete_credential();
        entry
            .set_password("isolated-test-value")
            .expect("save isolated credential");
        assert_eq!(
            entry.get_password().expect("read isolated credential"),
            "isolated-test-value"
        );
        entry
            .delete_credential()
            .expect("delete isolated credential");
        assert!(entry.get_password().is_err());
    }
}

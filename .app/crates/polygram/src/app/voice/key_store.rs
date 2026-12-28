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
    entry_named("GEMINI_API_KEY")
}

#[cfg(windows)]
fn entry_named(account: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("Polygram", account)
        .map_err(|error| format!("Диспетчер учётных данных недоступен: {error}"))
}

pub fn load_litellm() -> String {
    #[cfg(windows)]
    if let Ok(entry) = entry_named("LITELLM_API_KEY") {
        if let Ok(secret) = entry.get_password() {
            if !secret.trim().is_empty() {
                return secret;
            }
        }
    }
    std::env::var("LITELLM_API_KEY").unwrap_or_default()
}

pub fn save_litellm(secret: &str) -> Result<(), String> {
    if secret.trim().is_empty() {
        return Err(
            "Введите ключ LiteLLM или оставьте поле пустым для локального сервера без авторизации."
                .to_owned(),
        );
    }
    #[cfg(windows)]
    {
        entry_named("LITELLM_API_KEY")?
            .set_password(secret.trim())
            .map_err(|error| format!("Не удалось сохранить ключ LiteLLM: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = secret;
        Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
    }
}

pub fn delete_litellm() -> Result<(), String> {
    #[cfg(windows)]
    {
        match entry_named("LITELLM_API_KEY")?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("Не удалось удалить ключ LiteLLM: {error}")),
        }
    }
    #[cfg(not(windows))]
    {
        Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
    }
}

/// Собственный ключ пользователя для Claude Code.
pub(crate) fn load_claude_key() -> Option<String> {
    #[cfg(windows)]
    return entry_named("ANTHROPIC_API_KEY").ok()?.get_password().ok();
    #[cfg(not(windows))]
    None
}

pub(crate) fn save_claude_key(key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("Введите ключ API".to_owned());
    }
    #[cfg(windows)]
    {
        entry_named("ANTHROPIC_API_KEY")?
            .set_password(key.trim())
            .map_err(|error| format!("Не удалось сохранить ключ: {error}"))
    }
    #[cfg(not(windows))]
    Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
}

pub(crate) fn delete_claude_key() -> Result<(), String> {
    #[cfg(windows)]
    match entry_named("ANTHROPIC_API_KEY")?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("Не удалось удалить ключ: {error}")),
    }
    #[cfg(not(windows))]
    Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
}

/// Ключ, по которому агент находит этот Polygram через интернет.
pub(crate) fn load_agent_key() -> Option<String> {
    #[cfg(windows)]
    return entry_named("AGENT_ACCESS_KEY").ok()?.get_password().ok();
    #[cfg(not(windows))]
    None
}

pub(crate) fn save_agent_key(key: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        entry_named("AGENT_ACCESS_KEY")?
            .set_password(key)
            .map_err(|error| format!("Не удалось сохранить ключ агента: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = key;
        Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
    }
}

/// Секрет связи ноутбука с Claude Code на сервере.
pub(crate) fn load_link_secret(name: &str) -> Option<String> {
    #[cfg(windows)]
    return entry_named(name).ok()?.get_password().ok();
    #[cfg(not(windows))]
    {
        let _ = name;
        None
    }
}

pub(crate) fn save_link_secret(name: &str, secret: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        entry_named(name)?
            .set_password(secret)
            .map_err(|error| format!("Не удалось сохранить ключ связи: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = (name, secret);
        Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
    }
}

pub(crate) fn delete_link_secret(name: &str) -> Result<(), String> {
    #[cfg(windows)]
    match entry_named(name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("Не удалось удалить ключ связи: {error}")),
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        Ok(())
    }
}

pub(crate) fn load_source_secret(reference: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        entry_named(&format!("SOURCE_SECRET:{reference}"))?
            .get_password()
            .map_err(|error| format!("Не удалось прочитать секрет подключения: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = reference;
        Err("Системное хранилище секретов поддерживается только на Windows".to_owned())
    }
}

pub(crate) fn save_source_secret(reference: &str, secret: &str) -> Result<(), String> {
    if reference.trim().is_empty() {
        return Err("Не задан идентификатор секрета подключения.".to_owned());
    }
    if secret.trim().is_empty() {
        return Err("Введите секрет перед сохранением.".to_owned());
    }
    #[cfg(windows)]
    {
        entry_named(&format!("SOURCE_SECRET:{reference}"))?
            .set_password(secret.trim())
            .map_err(|error| format!("Не удалось сохранить секрет подключения: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = (reference, secret);
        Err("Системное хранилище секретов поддерживается только на Windows".to_owned())
    }
}

pub(crate) fn has_source_secret(reference: &str) -> bool {
    load_source_secret(reference).is_ok()
}

pub(crate) fn delete_source_secret(reference: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        match entry_named(&format!("SOURCE_SECRET:{reference}"))?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("Не удалось удалить секрет подключения: {error}")),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = reference;
        Err("Системное хранилище секретов поддерживается только на Windows".to_owned())
    }
}

impl super::VoiceState {
    /// Сохранить введённый ключ только в системном менеджере учётных данных.
    pub(super) fn save_gemini_key(&mut self) -> bool {
        let secret = self.key_input.trim().to_owned();
        match save(&secret) {
            Ok(()) => {
                self.gemini_key = secret;
                self.key_origin = GeminiKeyOrigin::CredentialManager;
                self.key_input.clear();
                self.key_notice = "Ключ сохранён в Диспетчере учётных данных Windows.".to_owned();
                self.status.error.clear();
                self.models.reset();
                true
            }
            Err(error) => {
                self.key_notice = error;
                false
            }
        }
    }

    /// Удалить сохранённый ключ и запретить облачный запуск до нового ввода.
    pub(super) fn delete_gemini_key(&mut self) -> bool {
        match delete() {
            Ok(()) => {
                self.gemini_key.clear();
                self.key_origin = GeminiKeyOrigin::None;
                self.key_input.clear();
                self.key_notice = "Сохранённый ключ удалён.".to_owned();
                self.models.reset();
                true
            }
            Err(error) => {
                self.key_notice = error;
                false
            }
        }
    }

    pub(super) fn save_litellm_key(&mut self) -> bool {
        let secret = self.litellm_key_input.trim().to_owned();
        match save_litellm(&secret) {
            Ok(()) => {
                self.litellm_key = secret;
                self.litellm_key_input.clear();
                self.litellm_key_notice = "Ключ LiteLLM сохранён в системном хранилище.".to_owned();
                true
            }
            Err(error) => {
                self.litellm_key_notice = error;
                false
            }
        }
    }

    pub(super) fn delete_litellm_key(&mut self) {
        match delete_litellm() {
            Ok(()) => {
                self.litellm_key.clear();
                self.litellm_key_input.clear();
                self.litellm_key_notice = "Ключ LiteLLM удалён.".to_owned();
            }
            Err(error) => self.litellm_key_notice = error,
        }
    }

    pub(crate) fn save_provider_secret(
        &mut self,
        provider: &str,
        secret: &str,
    ) -> Result<(), String> {
        let secret = secret.trim();
        if secret.is_empty() {
            return Err("Введите секрет перед сохранением.".to_owned());
        }
        match provider {
            "gemini" => {
                save(secret)?;
                self.gemini_key = secret.to_owned();
                self.key_origin = GeminiKeyOrigin::CredentialManager;
                self.key_notice = "Ключ Gemini сохранён в системном хранилище.".to_owned();
                self.models.reset();
                Ok(())
            }
            "litellm" => {
                save_litellm(secret)?;
                self.litellm_key = secret.to_owned();
                self.litellm_key_notice = "Ключ LiteLLM сохранён в системном хранилище.".to_owned();
                Ok(())
            }
            _ => Err(format!("Неизвестный провайдер секрета: {provider}")),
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

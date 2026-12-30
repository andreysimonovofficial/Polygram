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

/// Записи хранилища Windows, которые относятся к моделям. Ключи сервисов называются `SOURCE_SECRET:…`.
pub(crate) const GEMINI: &str = "GEMINI_API_KEY";
pub(crate) const LITELLM: &str = "LITELLM_API_KEY";
pub(crate) const CLAUDE: &str = "ANTHROPIC_API_KEY";
const AGENT: &str = "AGENT_ACCESS_KEY";
/// Что сказать человеку там, где он вводит ключ.
pub(crate) const WHERE_KEPT: &str =
    "Ключ хранится в защищённом хранилище Windows. Если Вы вошли в аккаунт Polygram, он появится и на других Ваших компьютерах, в пути он зашифрован.";

/// Подключение пришло с общей картой, а его ключ ещё нет.
pub(crate) const NO_SOURCE_KEY: &str = "На этом компьютере нет ключа этого подключения.";

/// Растёт при каждом изменении ключа: обмен между компьютерами начинается сразу.
static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn changes() -> u64 {
    CHANGES.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn source_name(reference: &str) -> String {
    format!("SOURCE_SECRET:{reference}")
}

#[cfg(windows)]
fn entry_named(account: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("Polygram", account)
        .map_err(|error| format!("Диспетчер учётных данных недоступен: {error}"))
}

/// `None` — такого ключа нет. Ошибка хранилища отсутствием ключа не считается.
pub(crate) fn read(name: &str) -> Result<Option<String>, String> {
    #[cfg(windows)]
    match entry_named(name)?.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(format!("Не удалось прочитать ключ: {error}")),
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
    }
}

pub(crate) fn write(name: &str, secret: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        entry_named(name)?
            .set_password(secret)
            .map_err(|error| format!("Не удалось сохранить ключ: {error}"))?;
        CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (name, secret);
        Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
    }
}

/// Отсутствующая запись не считается ошибкой.
pub(crate) fn remove(name: &str) -> Result<(), String> {
    #[cfg(windows)]
    match entry_named(name)?.delete_credential() {
        Ok(()) => {
            CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("Не удалось удалить ключ: {error}")),
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        Err("Системное хранилище ключей поддерживается только на Windows".to_owned())
    }
}

/// Когда ключ записан, в единицах времени Windows. Ноль — записи нет.
#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn written(name: &str) -> u64 {
    use std::ffi::c_void;
    /// Начало структуры CREDENTIALW: дальше времени записи читать нечего.
    #[repr(C)]
    struct Credential {
        flags: u32,
        kind: u32,
        target: *mut u16,
        comment: *mut u16,
        time_low: u32,
        time_high: u32,
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CredReadW(
            target: *const u16,
            kind: u32,
            flags: u32,
            credential: *mut *mut Credential,
        ) -> i32;
        fn CredFree(credential: *mut c_void);
    }
    const GENERIC: u32 = 1;
    // Так запись называет библиотека keyring.
    let target: Vec<u16> = format!("{name}.Polygram")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut found = std::ptr::null_mut();
    unsafe {
        if CredReadW(target.as_ptr(), GENERIC, 0, &mut found) == 0 || found.is_null() {
            return 0;
        }
        let time = u64::from((*found).time_high) << 32 | u64::from((*found).time_low);
        CredFree(found.cast());
        time
    }
}

#[cfg(not(windows))]
pub(crate) fn written(_name: &str) -> u64 {
    0
}

fn known(name: &str) -> Option<String> {
    read(name)
        .ok()
        .flatten()
        .filter(|secret| !secret.trim().is_empty())
}

/// Сначала читает системное хранилище, затем совместимые переменные среды.
pub fn load() -> LoadedGeminiKey {
    known(GEMINI)
        .map(|secret| LoadedGeminiKey {
            secret,
            origin: GeminiKeyOrigin::CredentialManager,
        })
        .unwrap_or_else(from_environment)
}

fn from_environment() -> LoadedGeminiKey {
    let mut variables = ["GEMINI_API_KEY", "GOOGLE_API_KEY"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok());
    variables
        .find(|secret| !secret.trim().is_empty())
        .map(|secret| LoadedGeminiKey {
            secret,
            origin: GeminiKeyOrigin::Environment,
        })
        .unwrap_or_default()
}

/// Сохранить новый ключ в Диспетчере учётных данных Windows.
pub fn save(secret: &str) -> Result<(), String> {
    if secret.trim().is_empty() {
        return Err("Введите ключ Gemini API".to_owned());
    }
    write(GEMINI, secret.trim())
}

pub fn delete() -> Result<(), String> {
    remove(GEMINI)
}

pub fn load_litellm() -> String {
    known(LITELLM).unwrap_or_else(|| std::env::var("LITELLM_API_KEY").unwrap_or_default())
}

pub fn save_litellm(secret: &str) -> Result<(), String> {
    if secret.trim().is_empty() {
        return Err(
            "Введите ключ LiteLLM или оставьте поле пустым для локального сервера без авторизации."
                .to_owned(),
        );
    }
    write(LITELLM, secret.trim())
}

pub fn delete_litellm() -> Result<(), String> {
    remove(LITELLM)
}

/// Собственный ключ пользователя для Claude Code.
pub(crate) fn load_claude_key() -> Option<String> {
    read(CLAUDE).ok().flatten()
}

pub(crate) fn save_claude_key(key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("Введите ключ API".to_owned());
    }
    write(CLAUDE, key.trim())
}

pub(crate) fn delete_claude_key() -> Result<(), String> {
    remove(CLAUDE)
}

/// Ключ, по которому агент находит этот Polygram через интернет. У каждого компьютера он свой.
pub(crate) fn load_agent_key() -> Option<String> {
    read(AGENT).ok().flatten()
}

pub(crate) fn save_agent_key(key: &str) -> Result<(), String> {
    write(AGENT, key)
}

/// Секрет связи ноутбука с Claude Code на сервере. У каждого компьютера он свой.
pub(crate) fn load_link_secret(name: &str) -> Option<String> {
    read(name).ok().flatten()
}

pub(crate) fn save_link_secret(name: &str, secret: &str) -> Result<(), String> {
    write(name, secret)
}

pub(crate) fn delete_link_secret(name: &str) -> Result<(), String> {
    remove(name)
}

pub(crate) fn load_source_secret(reference: &str) -> Result<String, String> {
    read(&source_name(reference))?.ok_or_else(|| NO_SOURCE_KEY.to_owned())
}

pub(crate) fn save_source_secret(reference: &str, secret: &str) -> Result<(), String> {
    if reference.trim().is_empty() {
        return Err("Не задан идентификатор секрета подключения.".to_owned());
    }
    if secret.trim().is_empty() {
        return Err("Введите секрет перед сохранением.".to_owned());
    }
    write(&source_name(reference), secret.trim())
}

pub(crate) fn has_source_secret(reference: &str) -> bool {
    load_source_secret(reference).is_ok()
}

pub(crate) fn delete_source_secret(reference: &str) -> Result<(), String> {
    remove(&source_name(reference))
}

impl super::VoiceState {
    /// Ключ модели пришёл с другого компьютера или удалён на нём. `None` — ключа больше нет.
    pub(crate) fn key_arrived(&mut self, name: &str, secret: Option<String>) {
        match name {
            GEMINI => {
                let loaded = secret.map_or_else(from_environment, |secret| LoadedGeminiKey {
                    secret,
                    origin: GeminiKeyOrigin::CredentialManager,
                });
                (self.gemini_key, self.key_origin) = (loaded.secret, loaded.origin);
                self.status.error.clear();
                self.models.reset();
            }
            LITELLM => self.litellm_key = secret.unwrap_or_default(),
            _ => {}
        }
    }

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

//! Ключи связи лежат в Диспетчере учётных данных Windows, а не в карте и файлах.

use crate::app::{paths, voice::key_store};

/// Тесты и карта в отдельной папке данных не входят в аккаунт: иначе пробная карта смешалась бы с настоящей.
fn separate() -> bool {
    cfg!(test) || paths::separate_data()
}

pub(super) fn load(name: &str) -> Option<String> {
    if separate() {
        None
    } else {
        key_store::load_link_secret(name)
    }
}

pub(super) fn save(name: &str, secret: &str) -> Result<(), String> {
    if separate() {
        Ok(())
    } else {
        key_store::save_link_secret(name, secret)
    }
}

pub(super) fn delete(name: &str) -> Result<(), String> {
    if separate() {
        Ok(())
    } else {
        key_store::delete_link_secret(name)
    }
}

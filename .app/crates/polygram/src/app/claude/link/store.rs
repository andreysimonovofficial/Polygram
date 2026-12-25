//! Секреты связи лежат в Диспетчере учётных данных Windows, а не в карте и файлах.

use crate::app::voice::key_store;

pub(super) const HOST: &str = "CLAUDE_SERVER_HOST";
pub(super) const LAPTOP: &str = "CLAUDE_SERVER_LAPTOP";

// Тесты не трогают настоящее хранилище пользователя.
pub(super) fn load(name: &str) -> Option<String> {
    if cfg!(test) { None } else { key_store::load_link_secret(name) }
}

pub(super) fn save(name: &str, secret: &str) -> Result<(), String> {
    if cfg!(test) { Ok(()) } else { key_store::save_link_secret(name, secret) }
}

pub(super) fn delete(name: &str) -> Result<(), String> {
    if cfg!(test) { Ok(()) } else { key_store::delete_link_secret(name) }
}

//! Локальные идентификаторы событий, сообщений и временных файлов.

use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Utc;

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Создаёт локально уникальный идентификатор без обращения к внешним сервисам.
pub(crate) fn unique_id(prefix: &str) -> String {
    let sequence = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(
        "{prefix}_{}_{sequence}",
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    )
}

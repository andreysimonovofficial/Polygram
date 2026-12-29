use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::app::usage::Usage;

/// Диагностика, которую локальный посредник атомарно пишет в JSON.
/// Поля сохраняют полный Python-протокол, даже когда кадр использует только состояние.
#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
pub struct VoiceStatus {
    #[serde(default)]
    pub mode: String,
    pub state: String,
    pub last_heard: String,
    pub response: String,
    pub error: String,
    pub level: f32,
    pub pid: u32,
    pub updated_at: String,
}

/// Финальное событие, ожидающее durable-сохранения в истории Sidebar.
#[derive(Clone, Debug)]
pub(crate) struct VoiceMessageEvent {
    pub event_id: String,
    pub target_id: String,
    pub last_heard: String,
    pub response: String,
    pub error: String,
    /// Реплика голосового звонка, а не ответ на текстовое поручение.
    pub call: bool,
    pub usage: Usage,
    pub path: PathBuf,
}

/// Кому звонят и что собеседник знает о себе.
pub(super) struct CallSpec {
    pub(super) target_id: String,
    pub(super) poly_description: String,
    pub(super) user_name: String,
    /// Контекст Отдела или Процесса; у Поли собственный промпт.
    pub(super) node_instruction: Option<String>,
    /// Последние слова разговора в чате: звонок его продолжает.
    pub(super) words: String,
    pub(super) voice: &'static str,
    /// С этим собеседником сегодня уже здоровались: достаточно «Алло».
    pub(super) greeted: bool,
    /// Что Поли помнит о человеке; у других собеседников пусто.
    pub(super) poly_memory: String,
    /// Поли сама возвращается к начатому сразу после приветствия.
    pub(super) raise_begun: bool,
}

fn default_poly_target() -> String {
    super::super::sidebar::model::AGENT_ROOT_ID.to_owned()
}

#[derive(Debug, Deserialize)]
pub(super) struct VoiceEventFile {
    pub(super) event_id: String,
    #[serde(default = "default_poly_target")]
    pub(super) target_id: String,
    #[serde(default)]
    pub(super) last_heard: String,
    #[serde(default)]
    pub(super) response: String,
    /// Ответы агентов, которые Поли сказала в этой реплике.
    #[serde(default)]
    pub(super) told: Vec<String>,
    #[serde(default)]
    pub(super) usage: Usage,
}

#[derive(Debug, Deserialize)]
pub(super) struct TextResultFile {
    pub(super) request_id: String,
    #[serde(default = "default_poly_target")]
    pub(super) target_id: String,
    pub(super) state: String,
    #[serde(default)]
    pub(super) response: String,
    #[serde(default)]
    pub(super) usage: Usage,
    #[serde(default)]
    pub(super) error: String,
}

pub(super) fn json_files(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    paths.sort();
    paths
}

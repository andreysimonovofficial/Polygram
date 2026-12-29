//! Голосовой контур Поли: Gemini Live, локальный режим, микрофон и диагностика.
//! Интерфейс встроен в Sidebar; отдельного окна Поли больше нет.

mod app_bridge;
mod config;
mod dictation;
pub(crate) mod hang_up;
pub(crate) mod hotkey;
mod inbox;
pub(crate) mod key_store;
mod models;
mod panel;
mod process;
mod protocol;
mod settings;
mod state;
mod text_request;

pub(crate) use config::{
    MediaConfig, ModelCapability, ModelProvider, NodeModelSource, VoiceMode,
    DEFAULT_IMAGE_MODEL, DEFAULT_LITELLM_BASE_URL, DEFAULT_LIVE_MODEL, DEFAULT_TEXT_MODEL,
};
pub(crate) use dictation::DictationStep;
pub(crate) use panel::VoicePanelData;
pub(crate) use process::MemoryRequest;
pub(crate) use protocol::VoiceMessageEvent;
pub use protocol::VoiceStatus;
pub(crate) use settings::{check_gemini, render_gemini_key, render_litellm, render_settings};
pub use state::VoiceState;
pub(crate) use text_request::{terminate_child, TextHistoryMessage, MEMORY};

#[cfg(test)]
mod tests;

//! Голосовой контур Поли: Gemini Live, локальный режим, микрофон и диагностика.
//! Интерфейс встроен в Sidebar; отдельного окна Поли больше нет.

mod app_bridge;
mod config;
mod dictation;
mod hotkey;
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
    is_nim_visual_model, MediaConfig, ModelCapability, ModelProvider, NodeModelSource, VoiceMode,
    DEFAULT_IMAGE_MODEL, DEFAULT_LITELLM_BASE_URL, DEFAULT_LIVE_MODEL, DEFAULT_TEXT_MODEL,
};
pub(crate) use dictation::DictationStep;
pub(crate) use panel::VoicePanelData;
pub(crate) use protocol::VoiceMessageEvent;
pub use protocol::VoiceStatus;
pub(crate) use settings::render_settings;
pub use state::VoiceState;
pub(crate) use text_request::TextHistoryMessage;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

pub(crate) const DEFAULT_TEXT_MODEL: &str = "gemini-3.5-flash-lite";
pub(crate) const DEFAULT_LIVE_MODEL: &str = "gemini-4-live";
pub(crate) const DEFAULT_IMAGE_MODEL: &str = "black-forest-labs/flux.2-klein-4b";
pub(crate) const DEFAULT_LITELLM_BASE_URL: &str = "https://ai.api.nvidia.com";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ModelProvider {
    #[default]
    Gemini,
    LiteLlm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModelCapability {
    Text,
    Image,
    Video,
    Voice,
}

pub(crate) fn is_nim_visual_model(model: &str) -> bool {
    matches!(
        model,
        "black-forest-labs/flux.2-klein-4b" | "black-forest-labs/flux-3-image-klein"
    )
}

pub(super) fn is_loopback_url(url: &str) -> bool {
    let normalized = url.trim().to_lowercase();
    normalized.contains("127.0.0.1") || normalized.contains("localhost")
}

impl ModelProvider {
    pub fn title(self) -> &'static str {
        match self {
            Self::Gemini => "Gemini",
            Self::LiteLlm => "LiteLLM",
        }
    }
}

/// Несекретная конфигурация плюс секрет, полученный только для конкретного запуска.
#[derive(Clone, Debug)]
pub(crate) struct MediaConfig {
    pub provider: ModelProvider,
    pub model: String,
    pub base_url: String,
    pub api_key: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NodeModelSource {
    Node,
    NodeType,
    Application,
}

pub(crate) struct ResolvedNodeModel {
    pub config: MediaConfig,
    pub source: NodeModelSource,
}

impl MediaConfig {
    pub fn missing_requirements(&self) -> Vec<String> {
        let mut missing = Vec::new();
        if self.model.trim().is_empty() {
            missing.push("модель изображений".to_owned());
        }
        match self.provider {
            ModelProvider::Gemini if self.api_key.trim().is_empty() => {
                missing.push("ключ Gemini".to_owned());
            }
            ModelProvider::LiteLlm if self.base_url.trim().is_empty() => {
                missing.push("адрес LiteLLM".to_owned());
            }
            _ => {}
        }
        missing
    }
}

/// Выбранный голосовой контур; для новой конфигурации по умолчанию Gemini.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum VoiceMode {
    #[serde(rename = "local")]
    Local,
    #[default]
    #[serde(rename = "gemini")]
    GeminiLive,
}

impl VoiceMode {
    /// Аргумент командной строки локального посредника.
    pub(super) fn argument(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::GeminiLive => "gemini",
        }
    }

    /// Понятное название режима в панели Поли.
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Local => "Локально",
            Self::GeminiLive => "Gemini Live",
        }
    }
}

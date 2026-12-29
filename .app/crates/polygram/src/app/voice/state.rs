use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Child;
use std::time::Instant;

use crate::app::sidebar::model::SidebarTargetKind;

use super::config::{
    is_loopback_url, is_nim_visual_model, MediaConfig, ModelCapability, ModelProvider,
    NodeModelSource, ResolvedNodeModel, VoiceMode, DEFAULT_IMAGE_MODEL, DEFAULT_LITELLM_BASE_URL,
    DEFAULT_LIVE_MODEL, DEFAULT_TEXT_MODEL,
};
use super::dictation::Dictation;
use super::hotkey::QuickCall;
use super::key_store;
use super::models;
use super::protocol::{VoiceMessageEvent, VoiceStatus};
use super::text_request;

/// Процесс прослушивания и его диагностика; голосовой режим по умолчанию выключен.
pub struct VoiceState {
    pub(super) mode: VoiceMode,
    text_provider: ModelProvider,
    image_provider: ModelProvider,
    video_provider: ModelProvider,
    pub(super) voice_provider: ModelProvider,
    text_model: String,
    department_text_model: String,
    process_text_model: String,
    image_model: String,
    video_model: String,
    live_model: String,
    pub(super) litellm_base_url: String,
    pub(super) litellm_key: String,
    pub(super) litellm_key_input: String,
    pub(super) litellm_key_notice: String,
    pub(super) text_model_manual: bool,
    pub(super) live_model_manual: bool,
    pub(super) models: models::ModelCatalog,
    pub(super) child: Option<Child>,
    /// Микрофон занят звонком Совещания.
    pub(crate) meeting_call: bool,
    /// Кому звонят сейчас или звонили последним.
    pub(super) call_target: Option<String>,
    pub(super) status: VoiceStatus,
    pub(super) last_read: Option<Instant>,
    pub(super) gemini_key: String,
    pub(super) key_origin: key_store::GeminiKeyOrigin,
    pub(super) key_input: String,
    pub(super) key_notice: String,
    pub(super) text_request: Option<text_request::TextRequest>,
    /// Помощник, загруженный заранее для следующего поручения.
    pub(super) helper: Option<text_request::Helper>,
    pub(super) helper_started: Option<Instant>,
    /// С кем уже созванивались после запуска Polygram.
    pub(super) greeted: std::collections::BTreeSet<String>,
    pub(crate) quick: QuickCall,
    pub(super) dictation: Option<Dictation>,
    /// Чат, в котором нажали «Диктовать», пока распознаются слова для другого.
    pub(super) next_dictation: Option<String>,
    /// Распознанный текст и чат, для которого его говорили.
    pub(super) dictated: Vec<(String, String)>,
    pub(super) dictation_notice: Option<(String, String)>,
    pub(super) pending_text_requests: VecDeque<text_request::TextRequestSpec>,
    pub(super) pending_events: Vec<VoiceMessageEvent>,
    pub(super) events_path: PathBuf,
    pub(super) requests_path: PathBuf,
    notes_revision: u64,
}

impl Default for VoiceState {
    fn default() -> Self {
        let loaded_key = key_store::load();
        Self {
            mode: VoiceMode::default(),
            text_provider: ModelProvider::Gemini,
            image_provider: ModelProvider::LiteLlm,
            video_provider: ModelProvider::Gemini,
            voice_provider: ModelProvider::Gemini,
            text_model: std::env::var("POLYGRAM_GEMINI_TEXT_MODEL")
                .unwrap_or_else(|_| DEFAULT_TEXT_MODEL.to_owned()),
            department_text_model: String::new(),
            process_text_model: String::new(),
            image_model: std::env::var("POLYGRAM_IMAGE_MODEL")
                .or_else(|_| std::env::var("POLYGRAM_GEMINI_IMAGE_MODEL"))
                .unwrap_or_else(|_| DEFAULT_IMAGE_MODEL.to_owned()),
            video_model: String::new(),
            live_model: std::env::var("POLYGRAM_GEMINI_LIVE_MODEL")
                .unwrap_or_else(|_| DEFAULT_LIVE_MODEL.to_owned()),
            litellm_base_url: std::env::var("LITELLM_BASE_URL")
                .unwrap_or_else(|_| DEFAULT_LITELLM_BASE_URL.to_owned()),
            litellm_key: key_store::load_litellm(),
            litellm_key_input: String::new(),
            litellm_key_notice: String::new(),
            text_model_manual: true,
            live_model_manual: true,
            models: models::ModelCatalog::default(),
            child: None,
            meeting_call: false,
            call_target: None,
            status: VoiceStatus {
                state: "stopped".to_owned(),
                ..VoiceStatus::default()
            },
            last_read: None,
            gemini_key: loaded_key.secret,
            key_origin: loaded_key.origin,
            key_input: String::new(),
            key_notice: String::new(),
            text_request: None,
            helper: None,
            helper_started: None,
            greeted: Default::default(),
            quick: QuickCall::default(),
            dictation: None,
            next_dictation: None,
            dictated: Vec::new(),
            dictation_notice: None,
            pending_text_requests: VecDeque::new(),
            pending_events: Vec::new(),
            events_path: PathBuf::from("logs/poly-events"),
            requests_path: PathBuf::from("logs/poly-requests"),
            notes_revision: 0,
        }
    }
}

impl VoiceState {
    /// Проверки не обращаются к Gemini ключом этого компьютера.
    #[cfg(test)]
    pub(crate) fn forget_key(&mut self) {
        self.gemini_key.clear();
    }

    /// Закрытое окно настроек клавишу больше не выбирает.
    pub(crate) fn stop_choosing_hotkey(&mut self) {
        if self.quick.choosing {
            self.quick.choose(false);
        }
    }

    pub(crate) fn mark_notes_changed(&mut self) {
        self.notes_revision = self.notes_revision.saturating_add(1);
    }

    pub(crate) fn consume_notes_change(&mut self) -> bool {
        if self.notes_revision == 0 {
            false
        } else {
            self.notes_revision = 0;
            true
        }
    }

    pub(crate) fn image_config(&self) -> MediaConfig {
        self.media_config(self.image_provider, &self.image_model)
    }

    pub(crate) fn text_config(&self) -> MediaConfig {
        self.media_config(self.text_provider, &self.text_model)
    }

    /// Разрешает модель узла: конкретный узел → тип узла → приложение.
    pub(crate) fn node_text_config(
        &self,
        target: SidebarTargetKind,
        node_model: &str,
    ) -> ResolvedNodeModel {
        if !node_model.trim().is_empty() {
            return ResolvedNodeModel {
                config: self.text_config_with_override(node_model),
                source: NodeModelSource::Node,
            };
        }
        let type_model = self.node_type_model(target);
        if !type_model.trim().is_empty() {
            return ResolvedNodeModel {
                config: self.text_config_with_override(type_model),
                source: NodeModelSource::NodeType,
            };
        }
        ResolvedNodeModel {
            config: self.text_config(),
            source: NodeModelSource::Application,
        }
    }

    pub(crate) fn node_type_model(&self, target: SidebarTargetKind) -> &str {
        match target {
            SidebarTargetKind::Department => &self.department_text_model,
            SidebarTargetKind::Process => &self.process_text_model,
            SidebarTargetKind::Poly | SidebarTargetKind::User => "",
        }
    }

    pub(crate) fn set_node_type_model(&mut self, target: SidebarTargetKind, model: String) {
        let model = model.trim().to_owned();
        match target {
            SidebarTargetKind::Department => self.department_text_model = model,
            SidebarTargetKind::Process => self.process_text_model = model,
            SidebarTargetKind::Poly | SidebarTargetKind::User => {}
        }
    }

    pub(crate) fn provider_used_by_nodes(
        &self,
        provider: ModelProvider,
        node_models: &[&String],
    ) -> bool {
        node_models
            .iter()
            .any(|model| self.override_provider(model) == provider)
    }

    fn override_provider(&self, value: &str) -> ModelProvider {
        let value = value.trim();
        if let Some(_) = value.strip_prefix("gemini:") {
            return ModelProvider::Gemini;
        }
        if let Some(_) = value.strip_prefix("litellm:") {
            return ModelProvider::LiteLlm;
        }
        if value.contains('/') {
            return ModelProvider::LiteLlm;
        }
        self.text_provider
    }

    fn text_config_with_override(&self, value: &str) -> MediaConfig {
        let value = value.trim();
        let (provider, model) = if let Some(model) = value.strip_prefix("gemini:") {
            (ModelProvider::Gemini, model)
        } else if let Some(model) = value.strip_prefix("litellm:") {
            (ModelProvider::LiteLlm, model)
        } else if value.contains('/') {
            // NIM и OpenAI-compatible model ID обычно имеют вид `vendor/model`.
            (ModelProvider::LiteLlm, value)
        } else {
            (self.text_provider, value)
        };
        self.media_config(provider, model)
    }

    pub(in crate::app) fn provider(&self, capability: ModelCapability) -> ModelProvider {
        match capability {
            ModelCapability::Text => self.text_provider,
            ModelCapability::Image => self.image_provider,
            ModelCapability::Video => self.video_provider,
            ModelCapability::Voice => self.voice_provider,
        }
    }

    pub(in crate::app) fn set_provider(
        &mut self,
        capability: ModelCapability,
        provider: ModelProvider,
    ) {
        match capability {
            ModelCapability::Text => self.text_provider = provider,
            ModelCapability::Image => self.image_provider = provider,
            ModelCapability::Video => self.video_provider = provider,
            ModelCapability::Voice => self.voice_provider = provider,
        }
    }

    pub(in crate::app) fn selected_model(&self, capability: ModelCapability) -> &str {
        match capability {
            ModelCapability::Text => &self.text_model,
            ModelCapability::Image => &self.image_model,
            ModelCapability::Video => &self.video_model,
            ModelCapability::Voice => &self.live_model,
        }
    }

    pub(in crate::app) fn select_model(&mut self, capability: ModelCapability, model: String) {
        if capability == ModelCapability::Image
            && self.image_provider == ModelProvider::LiteLlm
            && is_nim_visual_model(&model)
            && is_loopback_url(&self.litellm_base_url)
        {
            self.litellm_base_url = DEFAULT_LITELLM_BASE_URL.to_owned();
        }
        match capability {
            ModelCapability::Text => self.set_text_model(model),
            ModelCapability::Image => self.image_model = model,
            ModelCapability::Video => self.video_model = model,
            ModelCapability::Voice => self.set_live_model(model),
        }
    }

    pub(in crate::app) fn litellm_base_url(&self) -> &str {
        &self.litellm_base_url
    }

    pub(in crate::app) fn set_litellm_base_url(&mut self, value: String) {
        self.litellm_base_url = value;
    }

    fn media_config(&self, provider: ModelProvider, model: &str) -> MediaConfig {
        MediaConfig {
            provider,
            model: model.trim().to_owned(),
            base_url: match provider {
                ModelProvider::Gemini => "https://generativelanguage.googleapis.com".to_owned(),
                ModelProvider::LiteLlm => self.litellm_base_url.trim().to_owned(),
            },
            api_key: match provider {
                ModelProvider::Gemini => self.gemini_key.clone(),
                ModelProvider::LiteLlm => self.litellm_key.clone(),
            },
        }
    }

    /// Последний выбранный режим для сохранения без ключа и состояния процесса.
    pub(crate) fn mode(&self) -> VoiceMode {
        self.mode
    }

    pub(crate) fn text_model(&self) -> &str {
        let model = self.text_model.trim();
        if model.is_empty() {
            DEFAULT_TEXT_MODEL
        } else {
            model
        }
    }

    pub(crate) fn set_text_model(&mut self, model: String) {
        self.text_model = model.trim().to_owned();
        self.text_model_manual = true;
    }

    pub(crate) fn live_model(&self) -> &str {
        let model = self.live_model.trim();
        if model.is_empty() {
            DEFAULT_LIVE_MODEL
        } else {
            model
        }
    }

    pub(crate) fn set_live_model(&mut self, model: String) {
        self.live_model = model.trim().to_owned();
        self.live_model_manual = true;
    }

    /// Переключает контур только в остановленном состоянии и очищает старую ошибку.
    pub(crate) fn set_mode(&mut self, mode: VoiceMode) {
        if self.active() || self.mode == mode {
            return;
        }
        self.mode = mode;
        self.status = VoiceStatus {
            mode: mode.argument().to_owned(),
            state: "stopped".to_owned(),
            ..VoiceStatus::default()
        };
        self.last_read = None;
        let _ = std::fs::remove_file("logs/voice-status.json");
    }
}

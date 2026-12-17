//! Голосовой контур Поли: Gemini Live, локальный режим, микрофон и диагностика.
//! Интерфейс встроен в Sidebar; отдельного окна Поли больше нет.

mod key_store;
mod models;
mod panel;
mod settings;
mod text_request;

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{PolygramApp, persistence};

pub(crate) use panel::VoicePanelData;
pub(crate) use settings::render_settings;
pub(crate) use text_request::TextHistoryMessage;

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

fn is_loopback_url(url: &str) -> bool {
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
    fn argument(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::GeminiLive => "gemini",
        }
    }

    /// Понятное название режима в панели Поли.
    fn title(self) -> &'static str {
        match self {
            Self::Local => "Локально",
            Self::GeminiLive => "Gemini Live",
        }
    }
}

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
    pub path: PathBuf,
}

fn default_poly_target() -> String {
    super::sidebar::model::AGENT_ROOT_ID.to_owned()
}

#[derive(Debug, Deserialize)]
struct VoiceEventFile {
    event_id: String,
    #[serde(default = "default_poly_target")]
    target_id: String,
    #[serde(default)]
    last_heard: String,
    #[serde(default)]
    response: String,
}

#[derive(Debug, Deserialize)]
struct TextResultFile {
    request_id: String,
    #[serde(default = "default_poly_target")]
    target_id: String,
    state: String,
    #[serde(default)]
    response: String,
    #[serde(default)]
    error: String,
}

/// Процесс прослушивания и его диагностика; голосовой режим по умолчанию выключен.
pub struct VoiceState {
    mode: VoiceMode,
    text_provider: ModelProvider,
    image_provider: ModelProvider,
    video_provider: ModelProvider,
    voice_provider: ModelProvider,
    text_model: String,
    image_model: String,
    video_model: String,
    live_model: String,
    litellm_base_url: String,
    litellm_key: String,
    litellm_key_input: String,
    litellm_key_notice: String,
    text_model_manual: bool,
    live_model_manual: bool,
    models: models::ModelCatalog,
    child: Option<Child>,
    status: VoiceStatus,
    last_read: Option<Instant>,
    gemini_key: String,
    key_origin: key_store::GeminiKeyOrigin,
    key_input: String,
    key_notice: String,
    text_request: Option<text_request::TextRequest>,
    pending_events: Vec<VoiceMessageEvent>,
    events_path: PathBuf,
    requests_path: PathBuf,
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
            pending_events: Vec::new(),
            events_path: PathBuf::from("logs/poly-events"),
            requests_path: PathBuf::from("logs/poly-requests"),
        }
    }
}

impl VoiceState {
    pub(crate) fn active(&self) -> bool {
        self.child.is_some()
    }

    pub(crate) fn image_config(&self) -> MediaConfig {
        self.media_config(self.image_provider, &self.image_model)
    }

    pub(crate) fn text_config(&self) -> MediaConfig {
        self.media_config(self.text_provider, &self.text_model)
    }

    pub(super) fn provider(&self, capability: ModelCapability) -> ModelProvider {
        match capability {
            ModelCapability::Text => self.text_provider,
            ModelCapability::Image => self.image_provider,
            ModelCapability::Video => self.video_provider,
            ModelCapability::Voice => self.voice_provider,
        }
    }

    pub(super) fn set_provider(&mut self, capability: ModelCapability, provider: ModelProvider) {
        match capability {
            ModelCapability::Text => self.text_provider = provider,
            ModelCapability::Image => self.image_provider = provider,
            ModelCapability::Video => self.video_provider = provider,
            ModelCapability::Voice => self.voice_provider = provider,
        }
    }

    pub(super) fn selected_model(&self, capability: ModelCapability) -> &str {
        match capability {
            ModelCapability::Text => &self.text_model,
            ModelCapability::Image => &self.image_model,
            ModelCapability::Video => &self.video_model,
            ModelCapability::Voice => &self.live_model,
        }
    }

    pub(super) fn select_model(&mut self, capability: ModelCapability, model: String) {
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

    pub(super) fn litellm_base_url(&self) -> &str {
        &self.litellm_base_url
    }

    pub(super) fn set_litellm_base_url(&mut self, value: String) {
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

    fn start(&mut self) {
        if self.active() {
            return;
        }
        let python = PathBuf::from("voice/.venv/Scripts/python.exe");
        let script = PathBuf::from("voice/polygram_voice.py");
        if !python.exists() || !script.exists() {
            self.fail("Сначала выполните voice\\setup.ps1".to_owned());
            return;
        }
        if self.mode == VoiceMode::GeminiLive && self.voice_provider == ModelProvider::LiteLlm {
            self.fail("Для выбранного LiteLLM-голоса в MVP нет совместимого Live-контура. Выберите Gemini или локальный режим: настройки не будут подменены незаметно.".to_owned());
            return;
        }
        match self.mode {
            VoiceMode::Local => {
                let model = PathBuf::from("voice/models/vosk-model-small-ru-0.22");
                if !model.exists() {
                    self.fail("Сначала выполните voice\\setup.ps1".to_owned());
                    return;
                }
            }
            VoiceMode::GeminiLive => {
                if self.gemini_key.trim().is_empty() {
                    self.fail(
                        "Введите GEMINI_API_KEY в настройках Поли и нажмите «Сохранить ключ». Локальный режим работает без ключа."
                            .to_owned(),
                    );
                    return;
                }
            }
        }
        let log = std::fs::create_dir_all("logs").and_then(|_| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("logs/voice.log")
        });
        let log = match log {
            Ok(log) => log,
            Err(error) => {
                self.fail(format!("Не удалось открыть журнал Поли: {error}"));
                return;
            }
        };
        let stderr = match log.try_clone() {
            Ok(stderr) => stderr,
            Err(error) => {
                self.fail(error.to_string());
                return;
            }
        };
        let _ = std::fs::remove_file("logs/voice-status.json");
        let mut command = Command::new(python);
        command
            .arg(script)
            .args(["--mode", self.mode.argument()])
            .current_dir(std::env::current_dir().unwrap_or_default())
            .env("PYTHONIOENCODING", "utf-8")
            .env("POLYGRAM_VOICE_STATUS", "logs/voice-status.json")
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr));
        if self.mode == VoiceMode::GeminiLive {
            command
                .env("GEMINI_API_KEY", &self.gemini_key)
                .env("POLYGRAM_GEMINI_LIVE_MODEL", self.live_model());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        match command.spawn() {
            Ok(child) => {
                self.child = Some(child);
                self.status = VoiceStatus {
                    mode: self.mode.argument().to_owned(),
                    state: "starting".to_owned(),
                    ..VoiceStatus::default()
                };
                self.last_read = None;
            }
            Err(error) => self.fail(format!("Не удалось запустить Поли: {error}")),
        }
    }

    fn shutdown(&mut self) {
        self.stop();
        self.models.stop();
        if let Some(mut request) = self.text_request.take() {
            request.stop();
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let pid = child.id().to_string();
            let result = Command::new("taskkill")
                .args(["/PID", &pid, "/T", "/F"])
                .status();
            if result.is_err() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        self.status.state = "stopped".to_owned();
        self.status.error.clear();
        self.status.level = 0.0;
        self.last_read = None;
        let _ = std::fs::remove_file("logs/voice-status.json");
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

    fn start_text_request(
        &mut self,
        request_id: String,
        target_id: String,
        text: &str,
        history: &[TextHistoryMessage],
    ) -> Result<(), String> {
        if self.text_request.is_some() {
            return Err("Дождитесь завершения текущего текстового поручения Поли.".to_owned());
        }
        let request = text_request::TextRequest::spawn(
            request_id,
            target_id,
            text,
            history,
            self.text_config(),
            self.requests_path.clone(),
        )?;
        self.text_request = Some(request);
        if !self.active() {
            let _ = std::fs::remove_file("logs/voice-status.json");
            self.status.state = "executing".to_owned();
            self.status.error.clear();
        }
        Ok(())
    }

    pub(crate) fn text_request_active(&self) -> bool {
        self.text_request.is_some()
    }

    fn queue_event(&mut self, event: VoiceMessageEvent) {
        if event.event_id.is_empty()
            || self
                .pending_events
                .iter()
                .any(|pending| pending.event_id == event.event_id)
        {
            return;
        }
        self.pending_events.push(event);
    }

    fn ack_event(&mut self, event_id: &str) {
        let Some(index) = self
            .pending_events
            .iter()
            .position(|event| event.event_id == event_id)
        else {
            return;
        };
        let event = self.pending_events.remove(index);
        let _ = std::fs::remove_file(&event.path);
        if let Some(name) = event.path.file_name().and_then(|name| name.to_str()) {
            if let Some(request_id) = name.strip_suffix(".result.json") {
                let request_path = event
                    .path
                    .with_file_name(format!("{request_id}.request.json"));
                let _ = std::fs::remove_file(request_path);
            }
        }
    }

    fn tick(&mut self) -> Vec<VoiceMessageEvent> {
        if self
            .last_read
            .is_some_and(|last| last.elapsed() < Duration::from_millis(200))
        {
            return self.pending_events.clone();
        }
        self.last_read = Some(Instant::now());
        if let Ok(text) = std::fs::read_to_string("logs/voice-status.json") {
            if let Ok(status) = serde_json::from_str::<VoiceStatus>(&text) {
                self.status = status;
            }
        }
        let exited = self
            .child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
            .is_some();
        if exited {
            self.child = None;
            self.status.level = 0.0;
            if self.status.error.is_empty() {
                self.status.state = "stopped".to_owned();
            }
        }

        if let Some(request) = self.text_request.as_mut() {
            if let Some(event) = request.poll() {
                self.text_request = None;
                self.queue_event(event);
            }
        }
        self.scan_voice_events();
        self.scan_text_results();
        self.models.tick();
        self.pending_events.clone()
    }

    fn scan_voice_events(&mut self) {
        for path in json_files(&self.events_path) {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(event) = serde_json::from_str::<VoiceEventFile>(&text) else {
                continue;
            };
            self.queue_event(VoiceMessageEvent {
                event_id: event.event_id,
                target_id: event.target_id,
                last_heard: event.last_heard,
                response: event.response,
                error: String::new(),
                path,
            });
        }
    }

    fn scan_text_results(&mut self) {
        for path in json_files(&self.requests_path) {
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_none_or(|name| !name.ends_with(".result.json"))
            {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(result) = serde_json::from_str::<TextResultFile>(&text) else {
                continue;
            };
            let error = if result.state == "completed" {
                String::new()
            } else if result.error.is_empty() {
                "Текстовый запрос Поли завершился с ошибкой.".to_owned()
            } else {
                result.error
            };
            self.queue_event(VoiceMessageEvent {
                event_id: result.request_id,
                target_id: result.target_id,
                last_heard: String::new(),
                response: result.response,
                error,
                path,
            });
        }
    }

    fn fail(&mut self, error: String) {
        self.status.state = "error".to_owned();
        self.status.error = error;
        let _ = std::fs::remove_file("logs/voice-status.json");
    }

    fn state_text(&self) -> &str {
        if !self.active() && !self.text_request_active() && self.status.error.is_empty() {
            return "Выключена";
        }
        match self.status.state.as_str() {
            "starting" => "Запускается",
            "connecting" => "Подключается",
            "reconnecting" => "Переподключается",
            "loading_model" => "Загружает русскую модель",
            "listening" => "Слушает",
            "armed" => "Ждёт команду",
            "executing" => "Выполняет команду",
            "speaking" => "Отвечает",
            "error" => "Ошибка",
            "stopped" => "Остановлена",
            _ => "Проверьте статус",
        }
    }

    /// Название активного контура и его текущее состояние для панели.
    fn status_title(&self) -> String {
        format!("{} · {}", self.mode.title(), self.state_text())
    }
}

fn json_files(directory: &std::path::Path) -> Vec<PathBuf> {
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

impl PolygramApp {
    /// Принимает финальные сообщения и удаляет JSON только после durable-сохранения.
    pub(crate) fn tick_voice(&mut self) {
        let events = self.voice.tick();
        if events.is_empty() {
            return;
        }
        let mut changed = false;
        for event in &events {
            if event.target_id == super::sidebar::model::AGENT_ROOT_ID {
                changed |= self.sidebar.append_voice_turn(
                    &event.event_id,
                    &event.last_heard,
                    &event.response,
                    &event.error,
                );
            } else {
                let text = if event.error.is_empty() {
                    event.response.clone()
                } else {
                    event.error.clone()
                };
                changed |= self.sidebar.append_message_once(
                    &event.target_id,
                    super::sidebar::state::MessageRole::Agent,
                    text,
                    event.event_id.clone(),
                );
            }
        }
        if !changed {
            for event in &events {
                self.voice.ack_event(&event.event_id);
            }
            return;
        }
        match persistence::save_now_result(self) {
            Ok(()) => {
                for event in &events {
                    self.voice.ack_event(&event.event_id);
                }
            }
            Err(error) => eprintln!("Не удалось сохранить сообщения Поли: {error}"),
        }
    }

    pub(crate) fn submit_poly_text(&mut self) {
        self.submit_sidebar_text(&super::sidebar::model::SidebarTarget::poly());
    }

    /// Добавляет текст пользователя и запускает реальное TEXT-поручение выбранной цели.
    pub(crate) fn submit_sidebar_text(&mut self, target: &super::sidebar::model::SidebarTarget) {
        let text = self.sidebar.composer.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let target_id = target.id.as_str();
        let history: Vec<TextHistoryMessage> = self
            .sidebar
            .chats
            .get(target_id)
            .into_iter()
            .flatten()
            .rev()
            .take(20)
            .map(|message| TextHistoryMessage {
                role: match message.role {
                    super::sidebar::state::MessageRole::User => "user".to_owned(),
                    super::sidebar::state::MessageRole::Agent => "model".to_owned(),
                },
                text: message.text.clone(),
            })
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let request_id = super::sources::model::unique_id("poly_text");
        self.sidebar.append_message_once(
            target_id,
            super::sidebar::state::MessageRole::User,
            text.clone(),
            format!("{request_id}:user"),
        );
        self.sidebar.composer.clear();
        if let Err(error) =
            self.voice
                .start_text_request(request_id.clone(), target_id.to_owned(), &text, &history)
        {
            self.sidebar.append_message_once(
                target_id,
                super::sidebar::state::MessageRole::Agent,
                format!("Не удалось выполнить поручение: {error}"),
                format!("{request_id}:agent"),
            );
        }
        persistence::save_now(self);
    }

    /// Кнопка «Разговор»: всегда запускает Gemini Live или останавливает текущий разговор.
    pub(crate) fn toggle_gemini_live(&mut self) {
        if self.voice.active() {
            self.voice.stop();
        } else {
            self.voice.set_mode(VoiceMode::GeminiLive);
            self.voice.start();
        }
    }

    /// Останавливает микрофон и текстовый процесс при закрытии приложения.
    pub(crate) fn stop_voice(&mut self) {
        self.voice.shutdown();
    }
}

#[cfg(test)]
mod tests;

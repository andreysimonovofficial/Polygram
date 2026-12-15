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

use super::{persistence, PolygramApp};

pub(crate) use panel::VoicePanelData;
pub(crate) use settings::render_settings;
pub(crate) use text_request::TextHistoryMessage;

pub(crate) const DEFAULT_TEXT_MODEL: &str = "gemini-3.5-flash-lite";
pub(crate) const DEFAULT_LIVE_MODEL: &str = "gemini-4-live";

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
    pub last_heard: String,
    pub response: String,
    pub error: String,
    pub path: PathBuf,
}

#[derive(Debug, Deserialize)]
struct VoiceEventFile {
    event_id: String,
    #[serde(default)]
    last_heard: String,
    #[serde(default)]
    response: String,
}

#[derive(Debug, Deserialize)]
struct TextResultFile {
    request_id: String,
    state: String,
    #[serde(default)]
    response: String,
    #[serde(default)]
    error: String,
}

/// Процесс прослушивания и его диагностика; голосовой режим по умолчанию выключен.
pub struct VoiceState {
    mode: VoiceMode,
    text_model: String,
    live_model: String,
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
            text_model: std::env::var("POLYGRAM_GEMINI_TEXT_MODEL")
                .unwrap_or_else(|_| DEFAULT_TEXT_MODEL.to_owned()),
            live_model: std::env::var("POLYGRAM_GEMINI_LIVE_MODEL")
                .unwrap_or_else(|_| DEFAULT_LIVE_MODEL.to_owned()),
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
        text: &str,
        history: &[TextHistoryMessage],
    ) -> Result<(), String> {
        if self.text_request.is_some() {
            return Err("Дождитесь завершения текущего текстового поручения Поли.".to_owned());
        }
        let request = text_request::TextRequest::spawn(
            request_id,
            text,
            history,
            &self.gemini_key,
            self.text_model(),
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
            changed |= self.sidebar.append_voice_turn(
                &event.event_id,
                &event.last_heard,
                &event.response,
                &event.error,
            );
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

    /// Добавляет текст пользователя и запускает реальное TEXT-поручение без микрофона.
    pub(crate) fn submit_poly_text(&mut self) {
        let text = self.sidebar.composer.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let root_id = super::sidebar::model::AGENT_ROOT_ID;
        let history: Vec<TextHistoryMessage> = self
            .sidebar
            .chats
            .get(root_id)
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
            root_id,
            super::sidebar::state::MessageRole::User,
            text.clone(),
            format!("{request_id}:user"),
        );
        self.sidebar.composer.clear();
        if let Err(error) = self
            .voice
            .start_text_request(request_id.clone(), &text, &history)
        {
            self.sidebar.append_message_once(
                root_id,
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

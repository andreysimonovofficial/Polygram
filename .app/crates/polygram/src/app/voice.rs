//! Голосовой контур Поли: Gemini Live, локальный режим, микрофон и диагностика.
//! Интерфейс встроен в Sidebar; отдельного окна Поли больше нет.

mod key_store;
mod panel;
mod settings;

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::PolygramApp;

pub(crate) use panel::{render_panel, VoicePanelData};
pub(crate) use settings::render_settings;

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

/// Процесс прослушивания и его диагностика; голосовой режим по умолчанию выключен.
pub struct VoiceState {
    mode: VoiceMode,
    child: Option<Child>,
    status: VoiceStatus,
    last_read: Option<Instant>,
    gemini_key: String,
    key_origin: key_store::GeminiKeyOrigin,
    key_input: String,
    key_notice: String,
}

impl Default for VoiceState {
    fn default() -> Self {
        let loaded_key = key_store::load();
        Self {
            mode: VoiceMode::default(),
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
            command.env("GEMINI_API_KEY", &self.gemini_key);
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

    fn tick(&mut self) {
        if self
            .last_read
            .is_some_and(|last| last.elapsed() < Duration::from_millis(200))
        {
            return;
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
    }

    fn fail(&mut self, error: String) {
        self.status.state = "error".to_owned();
        self.status.error = error;
        let _ = std::fs::remove_file("logs/voice-status.json");
    }

    fn state_text(&self) -> &str {
        if !self.active() && self.status.error.is_empty() {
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

impl PolygramApp {
    /// Обновляет диагностику Поли и обнаруживает завершение её процесса.
    pub(crate) fn tick_voice(&mut self) {
        self.voice.tick();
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

    /// Останавливает микрофон при закрытии приложения.
    pub(crate) fn stop_voice(&mut self) {
        self.voice.stop();
    }
}

#[cfg(test)]
mod tests;

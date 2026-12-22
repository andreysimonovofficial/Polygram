use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::config::{ModelProvider, VoiceMode};
use super::protocol::VoiceStatus;
use super::state::VoiceState;
use super::text_request::{TextRequest, TextRequestSpec};
use super::VoiceMessageEvent;

impl VoiceState {
    pub(super) fn start(&mut self, poly_description: &str) {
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
                .env("POLYGRAM_GEMINI_LIVE_MODEL", self.live_model())
                .env("POLYGRAM_POLY_DESCRIPTION", poly_description);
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

    pub(super) fn shutdown(&mut self) {
        self.stop();
        self.models.stop();
        if let Some(mut request) = self.text_request.take() {
            request.stop();
        }
        self.pending_text_requests.clear();
    }

    pub(super) fn stop(&mut self) {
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

    pub(super) fn start_text_request(&mut self, spec: TextRequestSpec) -> Result<(), String> {
        if self.text_request.is_some() {
            self.pending_text_requests.push_back(spec);
            return Ok(());
        }
        self.activate_text_request(spec)
    }

    fn activate_text_request(&mut self, spec: TextRequestSpec) -> Result<(), String> {
        let request = TextRequest::spawn(spec, self.requests_path.clone())?;
        self.text_request = Some(request);
        if !self.active() {
            let _ = std::fs::remove_file("logs/voice-status.json");
            self.status.state = "executing".to_owned();
            self.status.error.clear();
        }
        Ok(())
    }

    /// Запускает следующий узел только после завершения предыдущего запроса.
    pub(super) fn pump_text_requests(&mut self) {
        if self.text_request.is_some() {
            return;
        }
        while let Some(spec) = self.pending_text_requests.pop_front() {
            let request_id = spec.request_id.clone();
            let target_id = spec.target_id.clone();
            match self.activate_text_request(spec) {
                Ok(()) => break,
                Err(error) => self.queue_event(VoiceMessageEvent {
                    event_id: request_id,
                    target_id,
                    last_heard: String::new(),
                    response: String::new(),
                    error: format!("Не удалось выполнить поручение: {error}"),
                    path: PathBuf::new(),
                }),
            }
        }
    }

    pub(super) fn fail(&mut self, error: String) {
        self.status.state = "error".to_owned();
        self.status.error = error;
        let _ = std::fs::remove_file("logs/voice-status.json");
    }
}

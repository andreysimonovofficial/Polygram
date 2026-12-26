use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::app::paths;

use super::config::{ModelProvider, VoiceMode};
use super::protocol::{CallSpec, VoiceStatus};
use super::state::VoiceState;
use super::text_request::{Helper, TextRequest, TextRequestSpec};
use super::VoiceMessageEvent;

/// Windows ограничивает одну переменную среды 32 767 знаками.
const INSTRUCTION_LIMIT: usize = 30_000;

impl VoiceState {
    pub(super) fn start(&mut self, call: &CallSpec) {
        if self.active() {
            return;
        }
        self.call_target = Some(call.target_id.clone());
        let python = paths::python();
        let script = paths::voice_script("polygram_voice.py");
        if !python.exists() || !script.exists() {
            self.fail(paths::voice_missing());
            return;
        }
        if self.mode == VoiceMode::GeminiLive && self.voice_provider == ModelProvider::LiteLlm {
            self.fail("Для выбранного LiteLLM-голоса в MVP нет совместимого Live-контура. Выберите Gemini или локальный режим: настройки не будут подменены незаметно.".to_owned());
            return;
        }
        match self.mode {
            VoiceMode::Local => {
                let model = paths::voice_model();
                if !model.exists() {
                    self.fail(paths::voice_missing());
                    return;
                }
            }
            VoiceMode::GeminiLive => {
                if self.gemini_key.trim().is_empty() {
                    self.fail(
                        "Введите ключ Gemini в настройках Поли и нажмите «Сохранить ключ». Локальный режим работает без ключа."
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
                .env("POLYGRAM_POLY_DESCRIPTION", &call.poly_description)
                .env("POLYGRAM_USER_NAME", &call.user_name)
                .env("POLYGRAM_CALL_TARGET", &call.target_id);
            if let Some(instruction) = &call.node_instruction {
                let instruction: String = instruction.chars().take(INSTRUCTION_LIMIT).collect();
                command.env("POLYGRAM_NODE_INSTRUCTION", instruction);
            }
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
        if let Some(helper) = self.helper.take() {
            helper.stop();
        }
        self.pending_text_requests.clear();
    }

    pub(super) fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let pid = child.id().to_string();
            let result = paths::hidden_command("taskkill")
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

    /// Человек пишет сообщение: к отправке помощник уже загрузится.
    /// Об ошибке запуска сообщит сама отправка.
    pub(crate) fn prepare_text_helper(&mut self) {
        if self.helper.is_none() {
            self.helper = Helper::start(&self.requests_path).ok();
        }
    }

    fn activate_text_request(&mut self, spec: TextRequestSpec) -> Result<(), String> {
        let request = TextRequest::spawn(spec, self.requests_path.clone(), self.helper.take())?;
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
                    call: false,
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

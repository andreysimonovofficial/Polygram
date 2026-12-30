use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::app::paths;

use super::config::{ModelProvider, VoiceMode};
use super::protocol::{CallSpec, VoiceStatus};
use super::state::VoiceState;
use super::text_request::{Helper, TextRequest, TextRequestSpec, MEMORY};
use super::VoiceMessageEvent;

/// Windows ограничивает одну переменную среды 32 767 знаками.
const INSTRUCTION_LIMIT: usize = 30_000;
const RESTART: Duration = Duration::from_secs(5);

/// Длинный ответ целиком лежит в чате, вслух нужен его смысл.
const NEWS_LIMIT: usize = 6_000;

/// Ответ агента, который Поли должна сказать вслух.
#[derive(Clone)]
pub(super) struct News {
    pub(super) id: String,
    from: String,
    text: String,
}

/// Разговор, который разбирается для памяти Поли.
pub(crate) struct MemoryRequest {
    pub(crate) request_id: String,
    pub(crate) text: String,
    pub(crate) rules: String,
}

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
                if !self.gemini_key.trim().is_empty() {
                    return self.start_live(call);
                } else {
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
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        match command.spawn() {
            Ok(child) => self.started(child),
            Err(error) => self.fail(format!("Не удалось запустить Поли: {error}")),
        }
    }

    fn started(&mut self, child: Child) {
        self.child = Some(child);
        self.status = VoiceStatus {
            mode: self.mode.argument().to_owned(),
            state: "starting".to_owned(),
            ..VoiceStatus::default()
        };
        self.last_read = None;
    }

    /// Звонок начинает уже загруженный помощник: микрофон слушает почти сразу после нажатия.
    fn start_live(&mut self, call: &CallSpec) {
        let _ = std::fs::remove_file("logs/voice-status.json");
        let text = |text: &str| text.chars().take(INSTRUCTION_LIMIT).collect::<String>();
        let order = serde_json::json!({
            "call": true,
            "environment": {
                "GEMINI_API_KEY": self.gemini_key,
                "POLYGRAM_VOICE_STATUS": "logs/voice-status.json",
                "POLYGRAM_GEMINI_LIVE_MODEL": self.live_model(),
                "POLYGRAM_POLY_DESCRIPTION": text(&call.poly_description),
                "POLYGRAM_USER_NAME": text(&call.user_name),
                "POLYGRAM_POLY_MEMORY": call.poly_memory,
                "POLYGRAM_CALL_BEGUN": if call.raise_begun { "1" } else { "" },
                "POLYGRAM_CALL_TARGET": call.target_id,
                "POLYGRAM_NODE_INSTRUCTION": text(call.node_instruction.as_deref().unwrap_or_default()),
                "POLYGRAM_CALL_WORDS": call.words,
                "POLYGRAM_CALL_VOICE": call.voice,
                "POLYGRAM_CALL_GREETED": if call.greeted { "1" } else { "" },
            },
        });
        let child = Helper::ready(self.helper.take(), &self.requests_path)
            .and_then(|helper| helper.assign_and_hold(&order));
        match child {
            Ok((child, input)) => {
                self.started(child);
                self.call_input = Some(input);
                if self.calls_poly() {
                    // Прошлый звонок закончился раньше, чем Поли успела это сказать.
                    for news in self.news.clone() {
                        self.send_news(&news);
                    }
                }
            }
            Err(error) => self.fail(error),
        }
    }

    fn send_news(&mut self, news: &News) -> bool {
        let line = serde_json::json!({ "id": news.id, "from": news.from, "text": news.text });
        self.call_input.as_mut().is_some_and(|input| {
            writeln!(input, "{line}")
                .and_then(|()| input.flush())
                .is_ok()
        })
    }

    /// Ответ агента для идущего звонка: Поли скажет его, когда человек договорит. `false` — звонка с ней нет.
    pub(crate) fn tell_poly(&mut self, id: &str, from: &str, text: &str) -> bool {
        let news = News {
            id: id.to_owned(),
            from: from.to_owned(),
            text: text.chars().take(NEWS_LIMIT).collect(),
        };
        let told = self.calls_poly() && self.send_news(&news);
        if told {
            self.news.push(news);
        }
        told
    }

    pub(crate) fn was_told(&mut self, ids: &[String]) {
        self.news.retain(|news| !ids.contains(&news.id));
    }

    /// Пока работает клавиша быстрого звонка, помощник загружен всегда. Иначе он ждёт недолго.
    pub(super) fn keep_helper_ready(&mut self) {
        let always = self.quick.ready() && !self.gemini_key.trim().is_empty();
        if let Some(helper) = self
            .helper
            .take_if(|helper| !helper.alive() || !always && helper.idle())
        {
            helper.stop();
        }
        // Помощник, который не загружается, не запускается снова и снова.
        if always
            && self.helper.is_none()
            && self.helper_started.is_none_or(|at| at.elapsed() > RESTART)
        {
            self.helper_started = Some(Instant::now());
            self.prepare_text_helper();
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
        if let Some(dictation) = self.dictation.take() {
            dictation.stop();
        }
        self.pending_text_requests.clear();
    }

    pub(super) fn stop(&mut self) {
        self.call_input = None;
        if let Some(mut child) = self.child.take() {
            let pid = child.id().to_string();
            let result = paths::hidden_command("taskkill")
                .args(["/PID", &pid, "/T", "/F"])
                .status();
            if result.is_err() {
                let _ = child.kill();
            }
            let _ = child.wait();
            super::hang_up::play();
        }
        self.status.state = "stopped".to_owned();
        self.status.error.clear();
        self.status.level = 0.0;
        self.last_read = None;
        let _ = std::fs::remove_file("logs/voice-status.json");
    }

    /// Разбирает разговор для памяти Поли обычной текстовой моделью.
    pub(crate) fn start_memory(&mut self, request: MemoryRequest) -> Result<(), String> {
        let config = self.text_config();
        self.start_text_request(TextRequestSpec {
            request_id: request.request_id,
            target_id: MEMORY.to_owned(),
            text: request.text,
            history: Vec::new(),
            files: Vec::new(),
            config,
            system_instruction: Some(request.rules),
            node_state: String::new(),
            poly_description: String::new(),
            user_name: String::new(),
            trigger_event_id: None,
            hop: 1,
            poly_memory: String::new(),
        })
    }

    pub(super) fn start_text_request(&mut self, spec: TextRequestSpec) -> Result<(), String> {
        // Память подождёт: она разберёт разговор позже вместе с этим сообщением.
        if let Some(mut memory) = self
            .text_request
            .take_if(|request| request.target_id() == MEMORY)
        {
            memory.stop();
        }
        if self.text_request.is_some() {
            // Слова человека (hop 0) не ждут работ, которые агенты начали сами.
            let queue = &mut self.pending_text_requests;
            let at = queue
                .iter()
                .position(|waiting| spec.hop == 0 && waiting.hop > 0)
                .unwrap_or(queue.len());
            queue.insert(at, spec);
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
        let quiet = spec.of_memory();
        let request = TextRequest::spawn(spec, self.requests_path.clone(), self.helper.take())?;
        self.text_request = Some(request);
        if !self.active() && !quiet {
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
                    usage: Default::default(),
                    path: PathBuf::new(),
                }),
            }
        }
    }

    /// Вместо звонка — программа, которая возвращает переданные ей строки.
    #[cfg(test)]
    pub(crate) fn call_for_tests(&mut self) -> impl FnOnce() -> String {
        let mut child = paths::hidden_command("findstr")
            .arg("^")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        self.call_input = child.stdin.take();
        let mut heard = child.stdout.take().unwrap();
        self.child = Some(child);
        self.call_target = Some(super::super::sidebar::model::AGENT_ROOT_ID.to_owned());
        move || {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut heard, &mut bytes).unwrap();
            String::from_utf8_lossy(&bytes).into_owned()
        }
    }

    #[cfg(test)]
    pub(crate) fn stop_call_for_tests(&mut self) {
        self.call_input = None;
        self.child.take().unwrap().wait().unwrap();
    }

    #[cfg(test)]
    pub(crate) fn untold(&self) -> Vec<&str> {
        self.news.iter().map(|news| news.id.as_str()).collect()
    }

    pub(super) fn fail(&mut self, error: String) {
        self.status.state = "error".to_owned();
        self.status.error = error;
        let _ = std::fs::remove_file("logs/voice-status.json");
    }
}

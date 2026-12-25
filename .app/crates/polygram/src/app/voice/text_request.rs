//! Одноразовый текстовый запрос Поли и его неблокирующий файловый протокол.

use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::app::paths;

use super::{MediaConfig, ModelProvider, VoiceMessageEvent};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(150);

#[derive(Clone, Debug, Serialize)]
pub(crate) struct TextHistoryMessage {
    pub role: String,
    pub text: String,
}

#[derive(Clone, Debug)]
pub(crate) struct TextRequestSpec {
    pub request_id: String,
    pub target_id: String,
    pub text: String,
    pub history: Vec<TextHistoryMessage>,
    pub config: MediaConfig,
    /// `None` сохраняет общий системный промпт Поли.
    pub system_instruction: Option<String>,
    /// Описание Поли дополняет её общий промпт; у других узлов пусто.
    pub poly_description: String,
    /// Входящее, для которого строится ответ; по нему очередь обновляет контекст.
    pub trigger_event_id: Option<String>,
    pub hop: u8,
}

#[derive(Serialize)]
struct TextRequestPayload<'a> {
    schema_version: u8,
    request_id: &'a str,
    target_id: &'a str,
    text: &'a str,
    text_model: &'a str,
    provider: &'a str,
    base_url: &'a str,
    history: &'a [TextHistoryMessage],
    system_instruction: Option<&'a str>,
    poly_description: &'a str,
    hop: u8,
}

#[derive(Debug, Deserialize)]
struct TextResult {
    request_id: String,
    state: String,
    #[serde(default)]
    response: String,
    #[serde(default)]
    error: String,
}

pub(crate) struct TextRequest {
    request_id: String,
    target_id: String,
    child: Option<Child>,
    result_path: PathBuf,
    started: Instant,
}

impl TextRequest {
    pub(crate) fn spawn(spec: TextRequestSpec, directory: PathBuf) -> Result<Self, String> {
        let TextRequestSpec {
            request_id,
            target_id,
            text,
            history,
            config,
            system_instruction,
            poly_description,
            trigger_event_id: _,
            hop,
        } = spec;
        if config.model.trim().is_empty() {
            return Err("Выберите текстовую модель в настройках Поли.".to_owned());
        }
        if config.provider == ModelProvider::Gemini && config.api_key.trim().is_empty() {
            return Err("Введите GEMINI_API_KEY в настройках Поли.".to_owned());
        }
        if config.provider == ModelProvider::LiteLlm && config.base_url.trim().is_empty() {
            return Err("Укажите адрес LiteLLM в настройках Поли.".to_owned());
        }
        let python = paths::python();
        let script = paths::voice_script("polygram_voice.py");
        if !python.exists() || !script.exists() {
            return Err(paths::voice_missing());
        }
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("Не удалось создать папку запросов Поли: {error}"))?;
        let request_path = directory.join(format!("{request_id}.request.json"));
        let result_path = directory.join(format!("{request_id}.result.json"));
        let payload = TextRequestPayload {
            schema_version: 1,
            request_id: &request_id,
            target_id: &target_id,
            text: &text,
            text_model: &config.model,
            provider: match config.provider {
                ModelProvider::Gemini => "gemini",
                ModelProvider::LiteLlm => "litellm",
            },
            base_url: &config.base_url,
            history: &history,
            system_instruction: system_instruction.as_deref(),
            poly_description: &poly_description,
            hop,
        };
        let data = serde_json::to_vec_pretty(&payload).map_err(|error| error.to_string())?;
        let temporary = directory.join(format!("{request_id}.request.tmp"));
        std::fs::write(&temporary, data)
            .and_then(|_| std::fs::rename(&temporary, &request_path))
            .map_err(|error| format!("Не удалось записать текстовый запрос Поли: {error}"))?;

        let log_path = directory.join(format!("{request_id}.log"));
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .map_err(|error| format!("Не удалось открыть журнал запроса Поли: {error}"))?;
        let stderr = log.try_clone().map_err(|error| error.to_string())?;
        let mut command = Command::new(python);
        command
            .arg(script)
            .arg("--mode")
            .arg("gemini")
            .arg("--request-file")
            .arg(&request_path)
            .arg("--result-file")
            .arg(&result_path)
            .env("PYTHONIOENCODING", "utf-8")
            .env(
                "GEMINI_API_KEY",
                if config.provider == ModelProvider::Gemini {
                    &config.api_key
                } else {
                    ""
                },
            )
            .env(
                "LITELLM_API_KEY",
                if config.provider == ModelProvider::LiteLlm {
                    &config.api_key
                } else {
                    ""
                },
            )
            .env("LITELLM_BASE_URL", &config.base_url)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let child = command
            .spawn()
            .map_err(|error| format!("Не удалось запустить текстовую Поли: {error}"))?;
        Ok(Self {
            request_id,
            target_id,
            child: Some(child),
            result_path,
            started: Instant::now(),
        })
    }

    pub(crate) fn target_id(&self) -> &str {
        &self.target_id
    }

    #[cfg(test)]
    pub(crate) fn pending_for_tests(
        request_id: String,
        target_id: String,
        result_path: PathBuf,
    ) -> Self {
        Self {
            request_id,
            target_id,
            child: None,
            result_path,
            started: Instant::now(),
        }
    }

    /// Проверяет terminal JSON и завершение процесса без блокирующего `wait`.
    pub(crate) fn poll(&mut self) -> Option<VoiceMessageEvent> {
        if self.result_path.exists() {
            let event = match std::fs::read_to_string(&self.result_path) {
                Ok(text) => match serde_json::from_str::<TextResult>(&text) {
                    Ok(result) if result.request_id == self.request_id => {
                        let error = if result.state == "completed" {
                            String::new()
                        } else if result.error.is_empty() {
                            "Текстовый запрос Поли завершился с ошибкой.".to_owned()
                        } else {
                            result.error
                        };
                        self.event(result.response, error)
                    }
                    Ok(_) => self.event(
                        String::new(),
                        "Поли вернула результат с несовпадающим request_id.".to_owned(),
                    ),
                    Err(error) => self.event(
                        String::new(),
                        format!("Не удалось прочитать ответ Поли: {error}"),
                    ),
                },
                Err(error) => self.event(
                    String::new(),
                    format!("Не удалось открыть ответ Поли: {error}"),
                ),
            };
            self.terminate();
            return Some(event);
        }

        let exited = self
            .child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten());
        if let Some(status) = exited {
            return Some(self.event(
                String::new(),
                format!("Текстовая Поли завершилась без результата: {status}."),
            ));
        }
        if self.started.elapsed() >= REQUEST_TIMEOUT {
            self.terminate();
            return Some(
                self.event(
                    String::new(),
                    "Время ожидания ответа Поли истекло. Поручение не повторялось автоматически."
                        .to_owned(),
                ),
            );
        }
        None
    }

    pub(crate) fn stop(&mut self) {
        self.terminate();
    }

    fn event(&self, response: String, error: String) -> VoiceMessageEvent {
        VoiceMessageEvent {
            event_id: self.request_id.clone(),
            target_id: self.target_id.clone(),
            last_heard: String::new(),
            response,
            error,
            call: false,
            path: self.result_path.clone(),
        }
    }

    fn terminate(&mut self) {
        if let Some(mut child) = self.child.take() {
            terminate_child(&mut child);
        }
    }
}

fn terminate_child(child: &mut Child) {
    if child.try_wait().ok().flatten().is_some() {
        return;
    }
    let pid = child.id().to_string();
    let result = paths::hidden_command("taskkill")
        .args(["/PID", &pid, "/T", "/F"])
        .status();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
}

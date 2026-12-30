//! Одноразовый текстовый запрос Поли и его неблокирующий файловый протокол.
//!
//! Помощник на Python загружается несколько секунд, поэтому запускается заранее,
//! пока человек ещё пишет, и ждёт одно поручение.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::app::{paths, usage::Usage};

use super::{protocol::VoiceStatus, MediaConfig, ModelProvider, VoiceMessageEvent};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(150);
/// Столько помощник ждёт поручения, прежде чем освободить память.
const IDLE: Duration = Duration::from_secs(5 * 60);
const LOG_LIMIT: u64 = 1_000_000;
/// Вместо узла: ответ идёт в память Поли, а не в чат.
pub(crate) const MEMORY: &str = "poly-memory";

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
    /// Файлы, которые человек приложил в этом разговоре: модель читает их сама.
    pub files: Vec<String>,
    pub config: MediaConfig,
    /// `None` сохраняет общий системный промпт Поли.
    pub system_instruction: Option<String>,
    /// Меняющееся состояние узла: идёт перед новым сообщением, а не в правилах.
    pub node_state: String,
    /// Описание Поли дополняет её общий промпт; у других узлов пусто.
    pub poly_description: String,
    /// Имя из настроек «Я»: Поли иногда обращается по нему.
    pub user_name: String,
    /// Входящее, для которого строится ответ; по нему очередь обновляет контекст.
    pub trigger_event_id: Option<String>,
    pub hop: u8,
    /// Что Поли помнит о человеке; у других узлов пусто.
    pub poly_memory: String,
}

impl TextRequestSpec {
    /// Разбор разговора для памяти: инструменты ему не нужны, а человек его не ждёт.
    pub(super) fn of_memory(&self) -> bool {
        self.target_id == MEMORY
    }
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
    files: &'a [String],
    system_instruction: Option<&'a str>,
    node_state: &'a str,
    poly_description: &'a str,
    user_name: &'a str,
    poly_memory: &'a str,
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
    #[serde(default)]
    usage: Usage,
}

/// Загруженный помощник, который ждёт одно поручение.
pub(crate) struct Helper {
    child: Child,
    started: Instant,
}

impl Helper {
    pub(crate) fn start(directory: &Path) -> Result<Self, String> {
        let python = paths::python();
        let script = paths::voice_script("polygram_voice.py");
        if !python.exists() || !script.exists() {
            return Err(paths::voice_missing());
        }
        std::fs::create_dir_all(directory)
            .map_err(|error| format!("Не удалось создать папку запросов Поли: {error}"))?;
        let log_path = directory.join("helper.log");
        if std::fs::metadata(&log_path).is_ok_and(|log| log.len() > LOG_LIMIT) {
            let _ = std::fs::remove_file(&log_path);
        }
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .map_err(|error| format!("Не удалось открыть журнал Поли: {error}"))?;
        let stderr = log.try_clone().map_err(|error| error.to_string())?;
        let mut command = Command::new(python);
        command
            .arg(script)
            .arg("--wait-request")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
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
            child,
            started: Instant::now(),
        })
    }

    /// Готовый помощник мог завершиться, пока ждал.
    pub(crate) fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub(crate) fn idle(&self) -> bool {
        self.started.elapsed() > IDLE
    }

    pub(crate) fn stop(mut self) {
        terminate_child(&mut self.child);
    }

    /// Уже загруженный помощник, иначе новый.
    pub(super) fn ready(helper: Option<Self>, directory: &Path) -> Result<Self, String> {
        match helper.and_then(|mut helper| helper.alive().then_some(helper)) {
            Some(helper) => Ok(helper),
            None => Self::start(directory),
        }
    }

    /// Передаёт поручение одной строкой: ключи не попадают ни на диск, ни в командную строку.
    pub(super) fn assign(self, order: &serde_json::Value) -> Result<Child, String> {
        self.assign_and_hold(order).map(|(child, _)| child)
    }

    /// Поручение длится, пока открыт возвращённый ввод.
    pub(super) fn assign_and_hold(
        mut self,
        order: &serde_json::Value,
    ) -> Result<(Child, ChildStdin), String> {
        let written = match self.child.stdin.take() {
            Some(mut input) => writeln!(input, "{order}").map(|()| input),
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        };
        match written {
            Ok(input) => Ok((self.child, input)),
            Err(error) => {
                self.stop();
                Err(format!("Не удалось передать поручение Поли: {error}"))
            }
        }
    }
}

pub(crate) struct TextRequest {
    request_id: String,
    target_id: String,
    child: Option<Child>,
    /// Уже написанная часть ответа.
    partial: String,
    result_path: PathBuf,
    started: Instant,
}

impl TextRequest {
    pub(crate) fn spawn(
        spec: TextRequestSpec,
        directory: PathBuf,
        helper: Option<Helper>,
    ) -> Result<Self, String> {
        let TextRequestSpec {
            request_id,
            target_id,
            text,
            history,
            files,
            config,
            system_instruction,
            node_state,
            poly_description,
            user_name,
            trigger_event_id: _,
            hop,
            poly_memory,
        } = spec;
        if config.model.trim().is_empty() {
            return Err("Выберите текстовую модель в настройках Поли.".to_owned());
        }
        if config.provider == ModelProvider::Gemini && config.api_key.trim().is_empty() {
            return Err("Введите ключ Gemini в настройках Поли.".to_owned());
        }
        if config.provider == ModelProvider::LiteLlm && config.base_url.trim().is_empty() {
            return Err("Укажите адрес LiteLLM в настройках Поли.".to_owned());
        }
        let helper = Helper::ready(helper, &directory)?;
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
            files: &files,
            system_instruction: system_instruction.as_deref(),
            node_state: &node_state,
            poly_description: &poly_description,
            user_name: &user_name,
            poly_memory: &poly_memory,
            hop,
        };
        let data = serde_json::to_vec_pretty(&payload).map_err(|error| error.to_string())?;
        let temporary = directory.join(format!("{request_id}.request.tmp"));
        std::fs::write(&temporary, data)
            .and_then(|_| std::fs::rename(&temporary, &request_path))
            .map_err(|error| format!("Не удалось записать текстовый запрос Поли: {error}"))?;

        let key = |provider| {
            if config.provider == provider {
                config.api_key.as_str()
            } else {
                ""
            }
        };
        let child = helper.assign(&serde_json::json!({
            "request": request_path,
            "result": result_path,
            "environment": {
                "GEMINI_API_KEY": key(ModelProvider::Gemini),
                "LITELLM_API_KEY": key(ModelProvider::LiteLlm),
                "LITELLM_BASE_URL": config.base_url,
            },
        }))?;
        Ok(Self {
            request_id,
            target_id,
            child: Some(child),
            partial: String::new(),
            result_path,
            started: Instant::now(),
        })
    }

    pub(crate) fn partial(&self) -> &str {
        &self.partial
    }

    pub(crate) fn request_id(&self) -> &str {
        &self.request_id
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
            partial: String::new(),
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
                        VoiceMessageEvent {
                            usage: result.usage,
                            ..self.event(result.response, error)
                        }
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
        // Файл может как раз заменяться; тогда часть ответа прочитается в следующий раз.
        if let Some(status) =
            std::fs::read_to_string(self.result_path.with_extension("status.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<VoiceStatus>(&text).ok())
        {
            self.partial = status.response;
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
            usage: Usage::default(),
            path: self.result_path.clone(),
        }
    }

    fn terminate(&mut self) {
        if let Some(mut child) = self.child.take() {
            terminate_child(&mut child);
        }
    }
}

pub(crate) fn terminate_child(child: &mut Child) {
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

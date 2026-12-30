use std::time::{Duration, Instant};

use super::protocol::{json_files, TextResultFile, VoiceEventFile, VoiceMessageEvent, VoiceStatus};
use super::state::VoiceState;
use crate::app::sidebar::model::AGENT_ROOT_ID;

impl VoiceState {
    pub(crate) fn active(&self) -> bool {
        self.child.is_some()
    }

    /// Собеседник звонка сейчас говорит.
    pub(crate) fn speaks(&self) -> bool {
        self.active() && self.status.state == "speaking"
    }

    /// Идёт звонок с самой Поли.
    pub(crate) fn calls_poly(&self) -> bool {
        self.active() && self.call_target.as_deref() == Some(AGENT_ROOT_ID)
    }

    pub(crate) fn has_text_request(&self, request_id: &str) -> bool {
        self.text_request
            .as_ref()
            .is_some_and(|request| request.request_id() == request_id)
            || self
                .pending_text_requests
                .iter()
                .any(|request| request.request_id == request_id)
            || self
                .pending_events
                .iter()
                .any(|event| event.event_id == request_id)
    }

    pub(crate) fn text_request_active(&self) -> bool {
        self.text_request.is_some() || !self.pending_text_requests.is_empty()
    }

    pub(crate) fn text_target_active(&self, target_id: &str) -> bool {
        self.text_request
            .as_ref()
            .is_some_and(|request| request.target_id() == target_id)
            || self
                .pending_text_requests
                .iter()
                .any(|request| request.target_id == target_id)
    }

    /// Часть ответа, которую модель уже написала этому чату.
    pub(crate) fn partial_answer(&self, target_id: &str) -> Option<&str> {
        self.text_request
            .as_ref()
            .filter(|request| request.target_id() == target_id)
            .map(|request| request.partial().trim())
            .filter(|text| !text.is_empty())
    }

    /// Ответ больше не нужен: модель останавливается, а очередь идёт дальше.
    pub(crate) fn cancel_text_request(&mut self, request_id: &str) {
        self.pending_text_requests
            .retain(|request| request.request_id != request_id);
        if let Some(mut request) = self
            .text_request
            .take_if(|request| request.request_id() == request_id)
        {
            request.stop();
        }
    }

    pub(super) fn queue_event(&mut self, event: VoiceMessageEvent) {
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

    pub(super) fn ack_event(&mut self, event_id: &str) {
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

    pub(super) fn tick(&mut self) -> Vec<VoiceMessageEvent> {
        if self
            .last_read
            .is_some_and(|last| last.elapsed() < Duration::from_millis(100))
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
            super::hang_up::play();
            self.child = None;
            self.call_input = None;
            self.status.level = 0.0;
            if self.status.error.is_empty() {
                self.status.state = "stopped".to_owned();
            }
        }

        self.tick_dictation();
        self.keep_helper_ready();
        if let Some(request) = self.text_request.as_mut() {
            if let Some(event) = request.poll() {
                self.text_request = None;
                self.queue_event(event);
            }
        }
        // Следующий запуск выполняет PolygramApp после записи ответов в Sidebar.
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
            self.was_told(&event.told);
            self.queue_event(VoiceMessageEvent {
                event_id: event.event_id,
                target_id: event.target_id,
                last_heard: event.last_heard,
                response: event.response,
                error: String::new(),
                call: true,
                usage: event.usage,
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
                call: false,
                usage: result.usage,
                path,
            });
        }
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
    pub(super) fn status_title(&self) -> String {
        format!("{} · {}", self.mode.title(), self.state_text())
    }
}

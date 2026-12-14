//! Проекция состояния Поли для обычного чата и кнопки «Разговор».

/// Непривязанная к `Child` проекция состояния для безопасной отрисовки панели.
pub(crate) struct VoicePanelData {
    pub active: bool,
    pub working: bool,
    pub status_title: String,
    pub button_status: String,
}

impl super::VoiceState {
    pub(crate) fn panel_data(&self) -> VoicePanelData {
        let text_active = self.text_request_active();
        let active = self.active();
        VoicePanelData {
            active,
            working: text_active
                || (active && matches!(self.status.state.as_str(), "executing" | "speaking")),
            status_title: self.status_title(),
            button_status: if text_active && !active {
                "Работа".to_owned()
            } else if !active && !text_active && !self.status.error.is_empty() {
                "Ошибка".to_owned()
            } else if !active && !text_active && self.status.error.is_empty() {
                "Выключена".to_owned()
            } else {
                match self.status.state.as_str() {
                    "starting" => "Запуск",
                    "connecting" | "reconnecting" => "Связь",
                    "loading_model" => "Модель",
                    "listening" => "Слушает",
                    "armed" => "Ждёт",
                    "executing" => "Работа",
                    "speaking" => "Ответ",
                    "error" => "Ошибка",
                    "stopped" => "Стоп",
                    _ => "Статус",
                }
                .to_owned()
            },
        }
    }
}

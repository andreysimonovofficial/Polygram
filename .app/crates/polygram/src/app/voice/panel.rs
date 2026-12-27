//! Проекция состояния Поли для обычного чата и кнопки «Звонок».

use super::DictationStep;

/// Непривязанная к `Child` проекция состояния для безопасной отрисовки панели.
#[derive(Default)]
pub(crate) struct VoicePanelData {
    pub working: bool,
    pub status_title: String,
    pub button_status: String,
    /// Звонок идёт именно с этим чатом: та же кнопка его завершает.
    pub in_call: bool,
    /// Чат не принимает звонки: кнопка серая и не нажимается.
    pub calls_off: bool,
    pub dictation: DictationStep,
    /// Микрофон занят звонком или записью для другого чата.
    pub dictation_busy: bool,
    pub dictation_notice: String,
}

impl super::VoiceState {
    pub(crate) fn panel_data(&self, target_id: &str, calls_off: bool) -> VoicePanelData {
        let text_active = self.text_request_active();
        // Состояние звонка относится только к тому, кому звонят.
        let here = self
            .call_target
            .as_deref()
            .is_none_or(|called| called == target_id);
        let active = self.active() && here;
        let error = here && !self.status.error.is_empty();
        VoicePanelData {
            working: text_active
                || (active && matches!(self.status.state.as_str(), "executing" | "speaking")),
            status_title: self.status_title(),
            in_call: active,
            calls_off,
            dictation: self.dictation_step(target_id),
            dictation_busy: self.active()
                || self.meeting_call
                || self.dictating() && self.dictation_step(target_id) == DictationStep::Off,
            dictation_notice: match &self.dictation_notice {
                Some((target, notice)) if target == target_id => notice.clone(),
                _ => String::new(),
            },
            button_status: if text_active && !active {
                "Работа".to_owned()
            } else if !active && error {
                "Ошибка".to_owned()
            } else if !active {
                "Звонок".to_owned()
            } else {
                match self.status.state.as_str() {
                    "starting" | "connecting" | "loading_model" => "Набор",
                    "reconnecting" => "Связь",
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

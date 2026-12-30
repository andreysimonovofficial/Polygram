//! Звонки: начать, переключить, закончить.

use super::*;

impl PolygramApp {
    /// Включает клавишу быстрого звонка.
    pub fn start_quick_call(&mut self, ctx: &egui::Context) {
        self.voice.quick.start(ctx);
    }

    /// Клавиша звонит Поли, а во время любого звонка кладёт трубку.
    pub(super) fn quick_call(&mut self) {
        if self.meetings.call.is_some() {
            self.end_meeting_call();
        } else if self.voice.active() {
            self.voice.stop();
        } else {
            self.toggle_call(&SidebarTarget::poly());
        }
    }

    /// Кнопка «Звонок»: звонит тому, чей чат открыт, или завершает звонок с ним.
    /// Звонок другому собеседнику сначала завершает текущий.
    pub(crate) fn toggle_call(&mut self, target: &SidebarTarget) {
        if self.voice.active() {
            let same = self.voice.call_target.as_deref() == Some(target.id.as_str());
            self.voice.stop();
            if same {
                return;
            }
        }
        let question = std::mem::take(&mut self.meetings.question);
        if self.answers_by_claude(&target.id) {
            self.toggle_direct_call(&target.id, &question);
            return;
        }
        if self.calls_off(&target.id) {
            return;
        }
        let mut words = self.call_words(&target.id);
        if !question.is_empty() {
            words = format!(
                "{words}\nПоли передала вопрос человека, начни с ответа на него: {question}"
            )
            .trim()
            .to_owned();
        }
        self.end_meeting_call();
        self.voice.set_mode(VoiceMode::GeminiLive);
        let poly = target.kind == SidebarTargetKind::Poly;
        let call = CallSpec {
            target_id: target.id.clone(),
            poly_description: self.sidebar.poly_description.clone(),
            user_name: self.sidebar.user_name.clone(),
            node_instruction: self.node_system_instruction(target, None),
            words,
            voice: self.voice_of(&target.id),
            greeted: !self.voice.greeted.insert(target.id.clone()),
            poly_memory: if poly {
                self.poly_memory()
            } else {
                String::new()
            },
            raise_begun: poly && self.begun_to_raise(),
        };
        self.voice.start(&call);
    }

    pub(crate) fn calls_off(&self, target_id: &str) -> bool {
        target_id != AGENT_ROOT_ID && self.sidebar.node_config(target_id).calls_off
    }

    /// Собеседника могли удалить с карты во время звонка.
    pub(super) fn end_call_with_deleted_node(&mut self) {
        let deleted = self.voice.active()
            && self.voice.call_target.as_deref().is_some_and(|id| {
                id != AGENT_ROOT_ID && !self.canvas.objects.iter().any(|object| object.id == id)
            });
        if deleted {
            self.voice.stop();
        }
    }

    /// Останавливает микрофон, активный текстовый процесс и очередь при закрытии приложения.
    pub(crate) fn stop_voice(&mut self) {
        self.end_meeting_call();
        self.voice.shutdown();
    }
}

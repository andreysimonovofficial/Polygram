//! «Повторить в новой ветке»: новая сессия от любого сообщения, при желании с корректировками.

use egui::{Margin, Vec2};
use polygram_canvas::modal;

use super::{
    model::AGENT_ROOT_ID,
    state::{MessageRole, SidebarMessage, SidebarState},
};
use crate::app::{persistence, PolygramApp};

const PROMPT: &str = "Повтори этот результат";
const AGAIN: &str = "Выполни этот запрос заново";

/// Окно ветки: от какого сообщения и с какой просьбой.
#[derive(Clone, Debug)]
pub struct BranchDraft {
    pub target_id: String,
    event_id: String,
    prompt: &'static str,
    text: String,
}

impl BranchDraft {
    pub fn new(state: &SidebarState, target_id: String, event_id: String) -> Self {
        let request = state.chats.get(&target_id).is_some_and(|messages| {
            messages.iter().any(|message| {
                message.role == MessageRole::User && message.event_id.as_deref() == Some(&event_id)
            })
        });
        let prompt = if request { AGAIN } else { PROMPT };
        Self {
            target_id,
            event_id,
            prompt,
            text: prompt.to_owned(),
        }
    }
}

/// Ветку начинают от любого сообщения в чате с агентом.
pub(super) fn step<'a>(
    state: &SidebarState,
    target_id: &str,
    message: &'a SidebarMessage,
) -> Option<&'a str> {
    if target_id != AGENT_ROOT_ID && state.node_entity(target_id).is_person() {
        return None;
    }
    state.session(target_id, message.session_id.as_deref()?)?;
    message.event_id.as_deref()
}

impl PolygramApp {
    fn start_branch(&mut self, draft: &BranchDraft) {
        let text = match draft.text.trim() {
            "" => draft.prompt,
            text => text,
        };
        if self
            .sidebar
            .begin_branch(&draft.target_id, &draft.event_id, text)
        {
            // Ошибка запуска уже показана ответом в самой ветке.
            let _ = self.queue_node_agent_reply(&draft.target_id, 0);
            persistence::save_now(self);
        }
    }
}

pub(super) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(mut draft) = app.sidebar.branch_draft.clone() else {
        return;
    };
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut confirm = false;
    egui::Modal::new(egui::Id::unique("branch_window"))
        .backdrop_color(egui::Color32::from_black_alpha(modal::MODAL_OVERLAY_ALPHA))
        .frame(modal::modal_frame())
        .show(ctx, |ui| {
            ui.set_width(440.0);
            close |= crate::app::controls::head(
                ui,
                "Повторить в новой ветке",
                "Добавьте корректировки, если они нужны",
                None,
            );
            egui::Frame::new()
                .inner_margin(Margin::symmetric(24, 8))
                .show(ui, |ui| {
                    ui.add_sized(
                        Vec2::new(400.0, 96.0),
                        crate::app::controls::area(&mut draft.text).hint_text(draft.prompt),
                    );
                });
            confirm = crate::app::controls::foot(ui, "Повторить");
        });
    if confirm {
        app.start_branch(&draft);
    }
    app.sidebar.branch_draft = (!close && !confirm).then_some(draft);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sidebar::sessions::SessionStatus;
    use crate::app::sidebar::state::{NodeAgentConfig, NodeEntityKind};

    #[test]
    fn any_message_of_an_agent_chat_starts_a_branch() {
        let mut state = SidebarState::default();
        let agent = |entity| NodeAgentConfig {
            entity,
            ..Default::default()
        };
        state.set_node_config("205", agent(NodeEntityKind::Agent));
        state.append_message_once(
            "205",
            MessageRole::User,
            "Нарисуй бургер".to_owned(),
            "question".to_owned(),
        );
        let session = state.session_of_event("205", "question").unwrap();
        state.complete_session(
            "205",
            &session,
            "Готово".to_owned(),
            "answer".to_owned(),
            Vec::new(),
            SessionStatus::Done,
        );
        let messages = state.chats["205"].clone();
        assert_eq!(step(&state, "205", &messages[0]), Some("question"));
        assert_eq!(step(&state, "205", &messages[1]), Some("answer"));

        let draft = |event: &str| BranchDraft::new(&state, "205".to_owned(), event.to_owned()).text;
        assert_eq!(draft("question"), AGAIN);
        assert_eq!(draft("answer"), PROMPT);

        state.finish_session("205", &session, SessionStatus::Error);
        assert_eq!(step(&state, "205", &messages[1]), Some("answer"));
        state.set_node_config("205", agent(NodeEntityKind::Me));
        assert_eq!(step(&state, "205", &messages[1]), None);
    }
}

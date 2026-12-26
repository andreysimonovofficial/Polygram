//! Постоянные сообщения, действия и навигация производственного чата.

use super::{control::ProductionControl, open_path::open_path};
use crate::app::{
    persistence,
    sidebar::branch::BranchDraft,
    sidebar::sessions::SessionStatus,
    sidebar::state::{ChatAction, ChatActionKind, ChatWidget, MessageRole},
    PolygramApp,
};

impl PolygramApp {
    pub(crate) fn execute_chat_action(&mut self, action: ChatAction) {
        let result = match action.kind {
            ChatActionKind::StartEnterprise { enterprise_id } => self
                .control_production(&enterprise_id, ProductionControl::Start)
                .map(|_| ()),
            ChatActionKind::TourEnterprise { enterprise_id } => {
                self.start_production_tour(&enterprise_id);
                Ok(())
            }
            ChatActionKind::ChooseFolder { enterprise_id } => {
                self.choose_enterprise_folder(&enterprise_id)
            }
            ChatActionKind::RetryProcess { process_id } => self
                .control_production(&process_id, ProductionControl::Retry)
                .map(|_| ()),
            ChatActionKind::SaveSecret {
                target_id,
                provider,
            } => {
                let input_id = format!("secret:{target_id}:{provider}");
                let secret = self
                    .sidebar
                    .secret_inputs
                    .remove(&input_id)
                    .unwrap_or_default();
                let source_ref = provider.strip_prefix("source:");
                let saved = if let Some(secret_ref) = source_ref {
                    crate::app::voice::key_store::save_source_secret(secret_ref, &secret)
                        .and_then(|()| self.actions.complete_secret(&target_id, secret_ref))
                } else {
                    self.voice.save_provider_secret(&provider, &secret)
                };
                match saved {
                    Ok(()) => {
                        self.sidebar.mark_secret_configured(&target_id, &provider);
                        self.append_agent_chat(
                            &target_id,
                            "Секрет сохранён в системном хранилище. Его значение не попало в чат.",
                            "secret-saved",
                            Vec::new(),
                        );
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            ChatActionKind::OpenPath { path } => open_path(&path),
            ChatActionKind::ForwardMessage {
                source_id,
                message_index,
            } => {
                self.sidebar.forward_message = Some((source_id, message_index));
                Ok(())
            }
            ChatActionKind::StopClaude { target_id } => {
                self.stop_claude(&target_id);
                Ok(())
            }
            ChatActionKind::RunClaudeHere { target_id } => {
                self.run_waiting_here(Some(&target_id));
                Ok(())
            }
            ChatActionKind::AnswerStep { target_id, session_id, step, allow } => {
                self.answer_step(&target_id, &session_id, &step, allow)
            }
            ChatActionKind::AutopilotOff { target_id } => {
                self.set_autopilot(&target_id, false);
                Ok(())
            }
            ChatActionKind::ConnectClaude => {
                self.open_settings(crate::app::settings_window::Section::Agents);
                Ok(())
            }
            ChatActionKind::OpenTodo { target_id } => {
                self.sidebar.open_todo(&target_id);
                Ok(())
            }
            ChatActionKind::RepeatInBranch {
                target_id,
                event_id,
            } => {
                self.sidebar.branch_draft =
                    Some(BranchDraft::new(&self.sidebar, target_id, event_id));
                Ok(())
            }
            ChatActionKind::MarkResult {
                process_id,
                message_index,
            } => {
                self.open_result_report(&process_id, message_index);
                Ok(())
            }
        };
        if let Err(error) = result {
            self.append_agent_chat(
                "agent-poly",
                format!("Действие не выполнено: {error}"),
                "production-action-error",
                Vec::new(),
            );
        }
        persistence::save_now(self);
    }

    pub(super) fn focus_and_select(&mut self, object_id: &str) {
        self.selected_objects = vec![object_id.to_owned()];
        self.sidebar.select_target(object_id.to_owned());
        self.focus_object(object_id.to_owned());
    }

    pub(super) fn append_production_notice(
        &mut self,
        enterprise_id: &str,
        text: &str,
        missing: Vec<String>,
        choose_folder: bool,
    ) {
        let mut actions = Vec::new();
        if choose_folder {
            actions.push(ChatAction {
                id: format!("choose-folder:{enterprise_id}"),
                label: "Выбрать папку".to_owned(),
                kind: ChatActionKind::ChooseFolder {
                    enterprise_id: enterprise_id.to_owned(),
                },
            });
        }
        self.append_agent_chat(
            enterprise_id,
            format!("{text}\nТребуется: {}", missing.join(", ")),
            "production-requirements",
            vec![ChatWidget::Actions { actions }],
        );
    }

    /// Сообщение текущего производственного цикла Процесса.
    pub(super) fn append_cycle_chat(
        &mut self,
        process_id: &str,
        text: String,
        event_prefix: &str,
        widgets: Vec<ChatWidget>,
    ) {
        let Some(session_id) = self.sidebar.running_production_session(process_id) else {
            self.append_agent_chat(process_id, text, event_prefix, widgets);
            return;
        };
        let event_id = crate::app::id::unique_id(&format!("{event_prefix}-{process_id}"));
        self.sidebar
            .append_to_session(process_id, &session_id, text, event_id, widgets);
        self.reveal_chat();
    }

    /// Последнее сообщение цикла: закрывает сессию и запускает автоархивацию.
    pub(super) fn finish_cycle_chat(
        &mut self,
        process_id: &str,
        text: String,
        event_prefix: &str,
        widgets: Vec<ChatWidget>,
        status: SessionStatus,
    ) {
        let session_id = self.sidebar.running_production_session(process_id);
        self.append_cycle_chat(process_id, text, event_prefix, widgets);
        if let Some(session_id) = session_id {
            self.sidebar.finish_session(process_id, &session_id, status);
        }
    }

    fn reveal_chat(&mut self) {
        if !self.sidebar.pinned {
            self.sidebar.pinned = true;
            self.sidebar.tree_preview = false;
            self.sidebar.process_preview = true;
        }
    }

    pub(crate) fn append_agent_chat(
        &mut self,
        target_id: &str,
        text: impl Into<String>,
        event_prefix: &str,
        widgets: Vec<ChatWidget>,
    ) {
        let event_id = crate::app::id::unique_id(&format!("{event_prefix}-{target_id}"));
        self.sidebar.append_widget_message_once(
            target_id,
            MessageRole::Agent,
            text.into(),
            event_id,
            widgets,
        );
        self.reveal_chat();
    }
}

pub(crate) fn production_start_actions(enterprise_id: &str) -> Vec<ChatWidget> {
    vec![ChatWidget::Actions {
        actions: vec![
            ChatAction {
                id: format!("tour:{enterprise_id}"),
                label: "Провести экскурсию".to_owned(),
                kind: ChatActionKind::TourEnterprise {
                    enterprise_id: enterprise_id.to_owned(),
                },
            },
            ChatAction {
                id: format!("start:{enterprise_id}"),
                label: "Запустить".to_owned(),
                kind: ChatActionKind::StartEnterprise {
                    enterprise_id: enterprise_id.to_owned(),
                },
            },
        ],
    }]
}

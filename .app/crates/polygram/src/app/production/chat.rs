//! Постоянные сообщения, действия и навигация производственного чата.

use super::{control::ProductionControl, open_path::open_path};
use crate::app::{
    persistence,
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
                match self.voice.save_provider_secret(&provider, &secret) {
                    Ok(()) => {
                        self.append_agent_chat(
                            &target_id,
                            format!(
                                "Секрет провайдера {provider} сохранён. Значение не записывается в историю."
                            ),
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
        if !self.sidebar.pinned {
            self.sidebar.pinned = true;
            self.sidebar.tree_preview = false;
            self.sidebar.process_preview = true;
        }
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

//! Действия кнопок в чате.

use super::{open_path::open_path, runs::RunControl};
use crate::app::{
    persistence,
    sidebar::branch::BranchDraft,
    sidebar::result_report::Proof,
    sidebar::state::{ChatAction, ChatActionKind, ChatWidget, MessageRole},
    PolygramApp,
};

/// Выбранный файл в сообщении: картинка видна сразу, остальное открывается кнопкой.
pub(crate) fn attachment(path: &std::path::Path) -> ChatWidget {
    let title = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Вложение")
        .to_owned();
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let path = path.to_string_lossy().into_owned();
    if matches!(
        extension.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp"
    ) {
        ChatWidget::Image {
            alt: title.clone(),
            title,
            path,
        }
    } else {
        ChatWidget::File {
            title,
            path,
            open_label: "Открыть".to_owned(),
        }
    }
}

impl PolygramApp {
    pub(crate) fn execute_chat_action(&mut self, action: ChatAction) {
        let result = match action.kind {
            ChatActionKind::StartEnterprise { enterprise_id: id }
            | ChatActionKind::RetryProcess { process_id: id } => {
                self.control_run(&id, RunControl::Start).map(|_| ())
            }
            ChatActionKind::TogglePause { target_id } => self
                .control_run(&target_id, RunControl::PauseToggle)
                .map(|_| ()),
            // Кнопки прежнего шаблона остались в старой переписке.
            ChatActionKind::TourEnterprise { .. } => {
                Err("экскурсию проводит Поли, попросите её об этом".to_owned())
            }
            ChatActionKind::ChooseFolder { enterprise_id } => {
                self.sidebar.open_settings(enterprise_id);
                Ok(())
            }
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
            ChatActionKind::Guide(ask) => self.guide_action(ask),
            ChatActionKind::AnswerChange { id, yes } => self.answer_change(&id, yes),
            ChatActionKind::UndoChange { id } => self.undo_change(&id),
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
            ChatActionKind::AnswerStep {
                target_id,
                session_id,
                step,
                allow,
                grant,
            } => self.answer_step(&target_id, &session_id, &step, allow, grant),
            ChatActionKind::AutopilotOff { target_id } => {
                self.set_autopilot(&target_id, false);
                Ok(())
            }
            ChatActionKind::ConnectClaude => {
                self.open_settings(crate::app::settings_window::Section::Accounts);
                Ok(())
            }
            ChatActionKind::OpenNote { note_id } => {
                if self.sidebar.notes.get(&note_id).is_some() {
                    self.open_note(&note_id);
                    Ok(())
                } else {
                    Err("этой заметки больше нет".to_owned())
                }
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
            ChatActionKind::AcceptResult {
                process_id,
                message_index,
            } => {
                let user = self.user_shown();
                self.accept_result(&process_id, message_index, &user)
            }
            ChatActionKind::ReturnResult {
                process_id,
                message_index,
            } => self.return_result(&process_id, message_index),
            ChatActionKind::AttachProof {
                process_id,
                message_index,
                link,
            } => {
                let picked = || {
                    rfd::FileDialog::new()
                        .set_title("Чем подтвердить результат")
                        .pick_file()
                        .map(Proof::File)
                };
                match link.map(Proof::Link).or_else(picked) {
                    Some(proof) => self.attach_proof(&process_id, message_index, proof),
                    None => Ok(()),
                }
            }
        };
        if let Err(error) = result {
            self.append_agent_chat(
                "agent-poly",
                format!("Действие не выполнено: {error}"),
                "action-error",
                Vec::new(),
            );
        }
        persistence::save_now(self);
    }

    pub(crate) fn reveal_chat(&mut self) {
        if let Some(target) = self.sidebar.selected_tree.clone() {
            self.sidebar
                .set_tab(&target, crate::app::sidebar::state::Tab::Chat);
        } else {
            self.sidebar.tab = crate::app::sidebar::state::Tab::Chat;
        }
        if !self.sidebar.pinned && !self.sidebar.full {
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

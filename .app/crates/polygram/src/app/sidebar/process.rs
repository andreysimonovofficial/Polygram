//! Правая часть Sidebar для выбранной Поли, Отдела или Процесса.

use egui::{
    containers::Panel, CornerRadius, CursorIcon, Frame, Key, Label, Margin, Rect, Response,
    RichText, Sense, Stroke, Ui, Vec2,
};

use polygram_canvas::Theme;

use crate::app::guide;
use super::{
    chat, composer, evidence,
    model::{SidebarTarget, SidebarTargetKind},
    notes_view, session_panel,
    sessions::SessionStatus,
    state::{ChatAction, ChatActionKind, NodeEntityKind, SidebarState, Tab},
    style, text,
};
use crate::app::{
    node_agents::SupervisorChild,
    runs::{RunLine, RunState},
    voice,
};

mod header;
pub(super) use header::*;
mod about;
use about::*;
mod progress;
use progress::*;

/// Ширина колонки текста на полном экране.
pub(super) const COLUMN: f32 = 780.0;
/// Заметки шире: слева от текста стоит их список.
const NOTES: f32 = 1040.0;

/// Возвращает действия composer для диспетчеризации реального агента.
pub fn show(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
    voice_data: &voice::VoicePanelData,
    supervisor_children: &[SupervisorChild],
    recipients: &[SidebarTarget],
    target_text_active: bool,
    claude_activity: Option<&str>,
    partial_answer: Option<&str>,
    waits_for_server: bool,
    paused: bool,
    run_line: Option<&RunLine>,
    meter: &super::usage_panel::Meter,
) -> composer::ComposerAction {
    let agent_active = state.agent_is_active(&target.id)
        || target_text_active
        || (target.kind == SidebarTargetKind::Poly && voice_data.working);
    if !state.is_shown() {
        return composer::ComposerAction::default();
    }
    let current_evidence = state.current_evidence(&target.id).cloned();
    let mut action = composer::ComposerAction::default();
    let contents = |ui: &mut Ui, state: &mut SidebarState| {
            action.pause = render_header(ui, state, target, Some(paused));
            render_tabs(ui, state, target);
            if state.tab != Tab::Chat {
                render_notes(ui, state, target);
                return;
            }
            action.description_save = render_description(ui, state, target);
            (action.open_session, action.usage) = session_panel::render_bar(ui, state, &target.id, paused, meter);
            render_waiting(ui, supervisor_children);
            let run_action = run_line.and_then(|line| render_run_line(ui, line, &target.id));
            let autopilot_off = render_autopilot(ui, state, &target.id);
            let shown = state
                .shown_session(&target.id)
                .map(|session| (session.id.clone(), session.status));
            let list_open = state.session_list_open;
            // Ход текущей работы не относится к открытой прошлой сессии.
            // У Поли запрос может идти в другой сессии, чем открытая.
            let other_poly_session = target.kind == SidebarTargetKind::Poly
                && target_text_active
                && !voice_data.working
                && shown
                    .as_ref()
                    .is_some_and(|(_, status)| *status != SessionStatus::Running);
            let agent_active = agent_active
                && !other_poly_session
                && (!state.viewed_sessions.contains_key(&target.id)
                    || shown
                        .as_ref()
                        .is_some_and(|(_, status)| *status == SessionStatus::Running));
            let working = agent_active
                || !paused
                    && shown
                        .as_ref()
                        .is_some_and(|(_, status)| *status == SessionStatus::Running);
            let entity = state.chat_entity(target);
            let composer_height = composer::composer_height(state, voice_data);
            let poly = target.kind == SidebarTargetKind::Poly;
            let questions = if poly && !working && !list_open { std::mem::take(&mut state.guide_questions) } else { Vec::new() };
            let questions_height = guide::chips::height(&ui.new_child(egui::UiBuilder::new().max_rect(column_rect(ui, COLUMN))), &questions);
            let messages_height = (ui.available_height() - composer_height - questions_height).max(0.0);
            if poly {
                guide::mark(ui, "chat", ui.max_rect());
            }
            ui.allocate_ui(Vec2::new(ui.available_width(), messages_height), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt((
                        "workspace_process_chat_scroll",
                        &target.id,
                        list_open,
                        shown.as_ref().map(|(id, _)| id.as_str()),
                    ))
                    .auto_shrink([false, false])
                    .stick_to_bottom(!list_open)
                    .show(ui, |ui| column(ui, COLUMN, |ui| {
                        Frame::new()
                            .inner_margin(Margin {
                                left: 16,
                                top: 4,
                                right: 16,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                if list_open {
                                    session_panel::render_list(ui, state, &target.id, paused);
                                    return;
                                }
                                if poly && !questions.is_empty() && shown.is_none() {
                                    chat::render_partial(ui, guide::chips::HELLO);
                                }
                                action.widget_actions =
                                    chat::render_messages(
                                        ui,
                                        state,
                                        &target.id,
                                        recipients,
                                        target.kind == SidebarTargetKind::Process,
                                        target.has_result,
                                    );
                                if working {
                                    if let Some(evidence) = &current_evidence {
                                        evidence::render(ui, evidence);
                                    }
                                    if let Some(text) = partial_answer {
                                        chat::render_partial(ui, text);
                                    }
                                    if target.kind == SidebarTargetKind::Poly {
                                        render_live_line(ui, "Поли работает…")
                                            .on_hover_text(&voice_data.status_title);
                                    } else if let Some(activity) = claude_activity {
                                        render_live_line(ui, activity);
                                        if waits_for_server && crate::app::controls::low_button(ui, "Выполнить здесь") {
                                            action.widget_actions.push(ChatAction {
                                                id: format!("run-claude-here:{}", target.id),
                                                label: "Выполнить здесь".to_owned(),
                                                kind: ChatActionKind::RunClaudeHere {
                                                    target_id: target.id.clone(),
                                                },
                                            });
                                        }
                                        if crate::app::controls::low_button(ui, "Остановить") {
                                            action.widget_actions.push(ChatAction {
                                                id: format!("stop-claude:{}", target.id),
                                                label: "Остановить".to_owned(),
                                                kind: ChatActionKind::StopClaude {
                                                    target_id: target.id.clone(),
                                                },
                                            });
                                        }
                                    } else {
                                        render_live_line(ui, "Агент работает…");
                                    }
                                } else if entity.is_person()
                                    && shown.as_ref().is_some_and(|(_, status)| {
                                        *status == SessionStatus::AwaitingHuman
                                    })
                                {
                                    let waiting = if entity == NodeEntityKind::Me {
                                        "Ожидает ответа"
                                    } else {
                                        "Ожидает ответа человека"
                                    };
                                    render_live_line(ui, waiting);
                                }
                            });
                    }));
            });
            action.widget_actions.extend(autopilot_off.into_iter().chain(run_action));
            // Пустая строка вопросов сдвигала бы поле ввода за край окна.
            if !questions.is_empty() {
                action.widget_actions.extend(column(ui, COLUMN, |ui| guide::chips::show(ui, &questions)));
            }
            let composer_action = column(ui, COLUMN, |ui| composer::render_composer(ui, state, target, recipients, voice_data));
            // Остальное приходит целиком: новая кнопка поля ввода не потеряется по пути.
            action = composer::ComposerAction {
                pause: action.pause,
                description_save: action.description_save.take(),
                widget_actions: std::mem::take(&mut action.widget_actions),
                open_session: action.open_session.take(),
                usage: action.usage.take(),
                ..composer_action
            };
    };
    panel(ui, state, contents);
    action
}

/// «Я» — человек, а не агент: чата и сессий здесь нет, только заметки.
pub fn show_user(ui: &mut Ui, state: &mut SidebarState) {
    if !state.is_shown() {
        return;
    }
    let target = SidebarTarget::user(&state.user_name);
    panel(ui, state, |ui, state| {
        render_header(ui, state, &target, None);
        render_tabs(ui, state, &target);
        render_notes(ui, state, &target);
    });
}

/// Панель рядом с картой или вместо неё, если чат развёрнут.
pub(super) fn panel(ui: &mut Ui, state: &mut SidebarState, contents: impl FnOnce(&mut Ui, &mut SidebarState)) {
    let frame = Frame::new().fill(style::BG);
    if state.full {
        egui::CentralPanel::default().frame(frame).show(ui, |ui| contents(ui, state));
        return;
    }
    let available_width = ui.available_width().max(0.0);
    let panel_id = ui.scope_id().with_salt(egui::IdSalt::new("workspace_process_sidebar"));
    let minimum_width = available_width.min(320.0);
    let maximum_width = available_width.min(720.0).max(minimum_width);
    Panel::left("workspace_process_sidebar")
        .default_size(state.process_width.min(maximum_width))
        .size_range(minimum_width..=maximum_width)
        .resizable(true)
        .frame(frame)
        .show(ui, |ui| contents(ui, state));
    let width = egui::containers::panel::PanelState::load(ui.ctx(), panel_id)
        .map(|panel| panel.outer_rect.width())
        .unwrap_or_else(|| available_width.min(state.process_width));
    if width >= 320.0 {
        state.process_width = width.clamp(320.0, 720.0);
    }
}

/// На широком экране текст идёт колонкой посередине: длинные строки трудно читать.
fn column_rect(ui: &Ui, width: f32) -> Rect {
    let rect = ui.available_rect_before_wrap();
    rect.shrink2(Vec2::new(((rect.width() - width) / 2.0).max(0.0), 0.0))
}

pub(super) fn column<R>(ui: &mut Ui, width: f32, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let rect = column_rect(ui, width);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_width(rect.width());
        contents(ui)
    })
    .inner
}

fn render_notes(ui: &mut Ui, state: &mut SidebarState, target: &SidebarTarget) {
    column(ui, NOTES, |ui| {
        Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| notes_view::render_tab(ui, state, &target.id));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_line_names_only_waiting_children() {
        let child = |name: &str, waiting| SupervisorChild {
            id: name.to_owned(),
            name: name.to_owned(),
            kind: polygram_core::NodeKind::Process,
            status: String::new(),
            waiting,
        };
        assert_eq!(waiting_line(&[child("Касса", false)]), None);
        assert_eq!(
            waiting_line(&[child("Склад", true), child("Касса", false)]).as_deref(),
            Some("«Склад» ждёт")
        );
        assert_eq!(
            waiting_line(&[child("Склад", true), child("Касса", true)]).as_deref(),
            Some("«Склад», «Касса» ждут")
        );
    }

    #[test]
    fn saved_panel_width_is_clamped_to_available_window() {
        for available in [400.0, 640.0, 1000.0] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            state.pinned = true;
            state.process_width = 720.0;
            let target = SidebarTarget::poly();
            let voice_data = crate::app::voice::VoicePanelData {
                working: false,
                status_title: String::new(),
                button_status: "Начать разговор".to_owned(),
                ..Default::default()
            };
            let mut measured_available = 0.0;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(available, 800.0), |ui| {
                        measured_available = ui.available_width();
                        let _ = show(ui, &mut state, &target, &voice_data, &[], &[], false, None, None, false, false, None, &Default::default());
                    });
                });
            });
            output.textures_delta.clear();
            assert_eq!(measured_available, available);
            assert!(
                state.process_width <= available,
                "panel exceeds available width {available}: {}",
                state.process_width
            );
        }
    }
}

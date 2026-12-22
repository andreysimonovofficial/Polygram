//! Правая часть Sidebar для выбранной Поли, Отдела или Процесса.

use egui::{
    containers::Panel, CornerRadius, CursorIcon, Frame, Key, Label, Margin, Rect, RichText, Sense,
    Stroke, TextEdit, Ui, Vec2,
};

use super::{
    chat, execution,
    model::{SidebarTarget, SidebarTargetKind},
    session_panel,
    sessions::SessionStatus,
    state::SidebarState,
    style, text,
};
use crate::app::{node_agents::SupervisorChild, voice};

pub const COMPOSER_HEIGHT: f32 = 145.0;

/// Возвращает действия composer для диспетчеризации реального агента.
pub fn show(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
    log_lines: &[execution::ExecutionLine],
    voice_data: &voice::VoicePanelData,
    supervisor_children: &[SupervisorChild],
    target_text_active: bool,
    paused: bool,
) -> chat::ComposerAction {
    let agent_active = state.agent_is_active(&target.id)
        || target_text_active
        || (target.kind == SidebarTargetKind::Poly && voice_data.working);
    if !state.pinned && !state.process_preview {
        return chat::ComposerAction::default();
    }
    let current_evidence = state.current_evidence(&target.id).cloned();
    let mut action = chat::ComposerAction::default();
    let available_width = ui.available_width().max(0.0);
    let panel_id = ui
        .scope_id()
        .with_salt(egui::IdSalt::new("workspace_process_sidebar"));
    let minimum_width = available_width.min(320.0);
    let maximum_width = available_width.min(720.0).max(minimum_width);
    let response = Panel::left("workspace_process_sidebar")
        .default_size(state.process_width.min(maximum_width))
        .size_range(minimum_width..=maximum_width)
        .resizable(true)
        .frame(
            Frame::new()
                .fill(style::BG)
                .inner_margin(Margin::same(0))
                .outer_margin(Margin::same(0)),
        )
        .show(ui, |ui| {
            render_header(ui, state, target);
            action.description_save = render_description(ui, state, target);
            render_chat_header(ui, state, target);
            action.open_session = session_panel::render_bar(ui, state, &target.id, paused);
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
            let human = target.kind != SidebarTargetKind::Poly
                && state.node_entity(&target.id) == super::state::NodeEntityKind::Human;
            let composer_height = chat::composer_height(ui, voice_data, human);
            let messages_height = (ui.available_height() - composer_height).max(0.0);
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
                    .show(ui, |ui| {
                        Frame::new()
                            .inner_margin(Margin {
                                left: 16,
                                top: 4,
                                right: 16,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 10.0;
                                if list_open {
                                    session_panel::render_list(ui, state, &target.id, paused);
                                    return;
                                }
                                if !supervisor_children.is_empty() {
                                    ui.label(
                                        RichText::new("ДЕТИ ОТДЕЛА")
                                            .font(style::semibold(11.0))
                                            .color(style::TEXT_DIM),
                                    );
                                    for child in supervisor_children {
                                        ui.horizontal_wrapped(|ui| {
                                            let kind = match child.kind {
                                                polygram_core::NodeKind::Department => "Отдел",
                                                _ => "Процесс",
                                            };
                                            ui.label(
                                                RichText::new(format!(
                                                    "{kind} «{}»: {}",
                                                    child.name, child.status
                                                ))
                                                .font(style::regular(11.5))
                                                .color(style::TEXT_SECONDARY),
                                            );
                                            let action_label = match child.kind {
                                                polygram_core::NodeKind::Process => {
                                                    "Написать процессу"
                                                }
                                                _ => "Написать отделу",
                                            };
                                            if ui.small_button(action_label).clicked() {
                                                action.write_to_child = Some(child.id.clone());
                                            }
                                        });
                                    }
                                    ui.add_space(4.0);
                                }
                                if let Some(outgoing) = state.outgoing_target.as_deref() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "Сообщение от этого Отдела → #{outgoing}"
                                            ))
                                            .font(style::medium(11.5))
                                            .color(style::GREEN),
                                        );
                                        if ui.small_button("Отмена").clicked() {
                                            action.clear_outgoing = true;
                                        }
                                    });
                                }
                                if human
                                    && shown.as_ref().is_some_and(|(_, status)| {
                                        *status == SessionStatus::AwaitingHuman
                                    })
                                {
                                    ui.label(
                                        RichText::new("Ожидает ответа человека")
                                            .font(style::medium(11.5))
                                            .color(style::TEXT_DIM),
                                    );
                                }
                                if agent_active {
                                    execution::render(
                                        ui,
                                        state,
                                        log_lines,
                                        current_evidence.as_ref(),
                                    );
                                }
                                action.widget_actions =
                                    chat::render_messages(ui, state, &target.id);
                            });
                    });
            });
            let composer_action = chat::render_composer(ui, state, target, voice_data);
            action.send = composer_action.send;
            action.attach_files = composer_action.attach_files;
            action.human_reply = composer_action.human_reply;
            action.talk = composer_action.talk;
            action.pause = composer_action.pause;
            action.single_cycle = composer_action.single_cycle;
        });
    let width = egui::containers::panel::PanelState::load(ui.ctx(), panel_id)
        .map(|panel| panel.outer_rect.width())
        .unwrap_or_else(|| available_width.min(state.process_width));
    if width >= 320.0 {
        state.process_width = width.clamp(320.0, 720.0);
    }
    action
}

fn render_header(ui: &mut Ui, state: &mut SidebarState, target: &SidebarTarget) {
    let header = Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 14,
            right: 16,
            bottom: 12,
        })
        .show(ui, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
            let settings_rect = Rect::from_min_size(
                egui::pos2(rect.right() - 26.0, rect.top()),
                Vec2::splat(26.0),
            );
            let settings = ui.interact(
                settings_rect,
                ui.scope_id().with("process_settings"),
                Sense::click(),
            );
            if settings.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                ui.painter()
                    .rect_filled(settings_rect, CornerRadius::same(4), style::HOVER_BG);
            }
            style::paint_icon(
                ui,
                Rect::from_center_size(settings_rect.center(), Vec2::splat(15.0)),
                "settings",
                if settings.hovered() {
                    style::TEXT
                } else {
                    style::TEXT_DIM
                },
            );
            if settings.clicked() {
                state.open_settings(target.id.clone());
            }
            settings
                .on_hover_text(target.settings_title())
                .on_hover_cursor(CursorIcon::PointingHand);

            style::paint_icon(
                ui,
                Rect::from_center_size(
                    egui::pos2(rect.left() + 8.0, rect.center().y),
                    Vec2::splat(16.0),
                ),
                target.icon_name,
                style::TEXT_SECONDARY,
            );
            let code = target.code();
            let code_width = code.as_ref().map_or(0.0, |code| {
                ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(code.clone(), style::mono(11.0), style::TEXT_DIM)
                        .size()
                        .x
                })
            });
            let code_gap = if code.is_some() { 8.0 } else { 0.0 };
            let name_rect = Rect::from_min_max(
                egui::pos2(rect.left() + 24.0, rect.top()),
                egui::pos2(
                    (settings_rect.left() - 10.0 - code_width - code_gap).max(rect.left() + 24.0),
                    rect.bottom(),
                ),
            );
            text::paint_single_line(
                ui,
                name_rect,
                &target.name,
                style::semibold(14.0),
                style::TEXT,
            );
            if let Some(code) = code {
                text::paint_single_line_right(
                    ui,
                    Rect::from_min_max(
                        egui::pos2(settings_rect.left() - 10.0 - code_width, rect.top()),
                        egui::pos2(settings_rect.left() - 10.0, rect.bottom()),
                    ),
                    code,
                    style::mono(11.0),
                    style::TEXT_DIM,
                );
            }
        });
    style::bottom_border(ui, header.response.rect);
}

fn render_description(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
) -> Option<(String, String)> {
    let mut saved = None;
    let section = Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 12,
            right: 16,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let (head_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
            text::paint_single_line(
                ui,
                Rect::from_min_size(head_rect.min, Vec2::new(head_rect.width() - 30.0, 22.0)),
                "ОПИСАНИЕ",
                style::semibold(11.0),
                style::TEXT_DIM,
            );
            let edit_rect = Rect::from_min_size(
                egui::pos2(head_rect.right() - 22.0, head_rect.top()),
                Vec2::splat(22.0),
            );
            let edit = ui.interact(
                edit_rect,
                ui.scope_id().with("edit_process_description"),
                Sense::click(),
            );
            if edit.hovered() || state.editing_description {
                ui.painter()
                    .rect_filled(edit_rect, CornerRadius::same(4), style::HOVER_BG);
            }
            if edit.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            style::paint_icon(
                ui,
                Rect::from_center_size(edit_rect.center(), Vec2::splat(13.0)),
                if state.editing_description {
                    "check"
                } else {
                    "pencil"
                },
                if state.editing_description {
                    style::GREEN
                } else if edit.hovered() {
                    style::TEXT
                } else {
                    style::TEXT_DIM
                },
            );
            let tooltip = if state.editing_description {
                "Сохранить описание"
            } else {
                "Редактировать описание"
            };
            edit.clone().on_hover_text(tooltip);

            let mut save = edit.clicked() && state.editing_description;
            if edit.clicked() && !state.editing_description {
                state.begin_description_edit(&target.description);
            }

            if state.editing_description {
                let edit_frame = Frame::new()
                    .fill(style::EDIT_BG)
                    .stroke(Stroke::new(1.0, style::EDIT_BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin {
                        left: 8,
                        top: 6,
                        right: 8,
                        bottom: 6,
                    })
                    .show(ui, |ui| {
                        ui.add_sized(
                            Vec2::new(ui.available_width(), 46.0),
                            TextEdit::multiline(&mut state.description_input)
                                .frame(Frame::NONE)
                                .font(style::regular(12.5))
                                .text_color(style::AGENT_TEXT)
                                .desired_width(f32::INFINITY),
                        )
                    });
                let response = edit_frame.inner;
                save |= response.has_focus()
                    && ui.input(|input| input.key_pressed(Key::Enter) && input.modifiers.command);
            } else {
                let placeholder = match target.kind {
                    SidebarTargetKind::Department => "Добавьте краткое описание Отдела.",
                    SidebarTargetKind::Process => "Добавьте краткое описание Процесса.",
                    SidebarTargetKind::Poly => "Добавьте краткое описание Поли.",
                };
                let (value, color) = if target.description.is_empty() {
                    (placeholder, style::TEXT_DIM)
                } else {
                    (target.description.as_str(), style::TEXT_SECONDARY)
                };
                ui.add(
                    Label::new(
                        RichText::new(value)
                            .font(style::regular(12.5))
                            .line_height(Some(18.125))
                            .color(color),
                    )
                    .wrap(),
                );
            }
            if save {
                saved = Some((target.id.clone(), state.save_description()));
            }
        });
    style::bottom_border(ui, section.response.rect);
    saved
}

fn render_chat_header(ui: &mut Ui, state: &SidebarState, target: &SidebarTarget) {
    Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 10,
            right: 16,
            bottom: 8,
        })
        .show(ui, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
            let title = if target.kind == SidebarTargetKind::Poly {
                target.chat_title().to_owned()
            } else {
                format!(
                    "{} · {}",
                    target.chat_title(),
                    state.node_entity(&target.id).title().to_uppercase()
                )
            };
            text::paint_single_line(ui, rect, &title, style::semibold(11.0), style::TEXT_DIM);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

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
            };
            let mut measured_available = 0.0;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(available, 800.0), |ui| {
                        measured_available = ui.available_width();
                        let _ = show(ui, &mut state, &target, &[], &voice_data, &[], false, false);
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

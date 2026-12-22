//! Сообщения выбранного чата и нижнее поле ввода из референса.

use egui::{
    Align, CornerRadius, CursorIcon, FontId, Frame, Key, Label, Layout, Margin, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};

use super::{
    model::{SidebarTarget, SidebarTargetKind},
    state::{ChatAction, ChatActionKind, ChatWidget, MessageRole, SidebarMessage, SidebarState},
    style, text,
};
use crate::app::voice::VoicePanelData;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ComposerAction {
    pub send: bool,
    pub attach_files: bool,
    pub human_reply: bool,
    pub talk: bool,
    pub pause: bool,
    pub single_cycle: bool,
    pub write_to_child: Option<String>,
    pub clear_outgoing: bool,
    pub description_save: Option<(String, String)>,
    pub widget_actions: Vec<ChatAction>,
    /// Переход в исходную сессию другого чата.
    pub open_session: Option<super::sessions::SessionLink>,
}

pub fn render_messages(ui: &mut Ui, state: &mut SidebarState, target_id: &str) -> Vec<ChatAction> {
    let mut actions = Vec::new();
    let shown = state
        .shown_session(target_id)
        .map(|session| session.id.clone());
    // Номер остаётся номером в полной ленте: по нему работает «Передать».
    let messages: Vec<(usize, SidebarMessage)> = state
        .chats
        .get(target_id)
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, message)| message.session_id == shown)
        .map(|(index, message)| (index, message.clone()))
        .collect();
    for (message_index, message) in &messages {
        render_message(ui, state, target_id, message, *message_index, &mut actions);
    }
    actions
}

fn wrap_text_to_width(ui: &mut Ui, text: &str, font: FontId, max_width: f32) -> String {
    if text.is_empty() || max_width <= 0.0 {
        return text.to_owned();
    }
    ui.fonts_mut(|fonts| {
        let mut output = String::new();
        let mut line = String::new();
        for character in text.chars() {
            if character == '\n' {
                output.push_str(&line);
                output.push('\n');
                line.clear();
                continue;
            }
            let mut candidate = line.clone();
            candidate.push(character);
            let width = fonts
                .layout_no_wrap(candidate, font.clone(), style::TEXT)
                .size()
                .x;
            if width > max_width && !line.is_empty() {
                output.push_str(&line);
                output.push('\n');
                line.clear();
            }
            line.push(character);
        }
        output.push_str(&line);
        output
    })
}

fn render_message(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    message: &SidebarMessage,
    message_index: usize,
    actions: &mut Vec<ChatAction>,
) -> Rect {
    let user = message.role == MessageRole::User;
    let mut bubble_rect = Rect::NOTHING;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let layout = if user {
            Layout::right_to_left(Align::Min)
        } else {
            Layout::left_to_right(Align::Min)
        };
        ui.with_layout(layout, |ui| {
            ui.set_max_width(ui.available_width() * 0.86);
            let response = Frame::new()
                .fill(if user {
                    style::HOVER_BG
                } else {
                    style::AGENT_BUBBLE_BG
                })
                .stroke(Stroke::new(
                    1.0,
                    if user {
                        style::BORDER
                    } else {
                        style::CHIP_BORDER
                    },
                ))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin {
                    left: 11,
                    top: 8,
                    right: 11,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        if let Some(source_name) = message.source_name.as_deref() {
                            ui.label(
                                RichText::new(format!("От узла «{source_name}»"))
                                    .font(style::medium(10.5))
                                    .color(style::TEXT_DIM),
                            );
                        }
                        if !message.text.is_empty() {
                            let font = style::regular(12.5);
                            ui.add(
                                Label::new(
                                    RichText::new(&message.text)
                                        .font(font)
                                        .line_height(Some(18.125))
                                        .color(if user { style::TEXT } else { style::AGENT_TEXT }),
                                )
                                .wrap(),
                            );
                        }
                        for (widget_index, widget) in message.widgets.iter().enumerate() {
                            let instance_id = widget_instance_id(
                                target_id,
                                message.event_id.as_deref(),
                                message_index,
                                widget_index,
                            );
                            render_widget(ui, state, target_id, &instance_id, widget, actions);
                        }
                    });
                });
            bubble_rect = response.response.rect;
        });
        ui.with_layout(layout, |ui| {
            // Старые сообщения хранят вместо времени слово «сейчас».
            if message.time != "сейчас" {
                ui.label(
                    RichText::new(&message.time)
                        .font(style::mono(10.0))
                        .color(style::TEXT_DIM),
                );
            }
            if ui.small_button("Передать").clicked() {
                actions.push(ChatAction {
                    id: format!("forward:{target_id}:{message_index}"),
                    label: "Передать".to_owned(),
                    kind: ChatActionKind::ForwardMessage {
                        source_id: target_id.to_owned(),
                        message_index,
                    },
                });
            }
        });
    });
    bubble_rect
}

fn widget_instance_id(
    target_id: &str,
    event_id: Option<&str>,
    message_index: usize,
    widget_index: usize,
) -> String {
    format!(
        "chat-widget:{target_id}:{}:{message_index}:{widget_index}",
        event_id.unwrap_or("no-event")
    )
}

fn render_widget(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    instance_id: &str,
    widget: &ChatWidget,
    actions: &mut Vec<ChatAction>,
) {
    ui.push_id(instance_id, |ui| {
        render_widget_content(ui, state, target_id, instance_id, widget, actions);
    });
}

fn render_widget_content(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    instance_id: &str,
    widget: &ChatWidget,
    actions: &mut Vec<ChatAction>,
) {
    match widget {
        ChatWidget::Status { text } => {
            ui.add_space(4.0);
            let wrapped = wrap_text_to_width(ui, text, style::medium(11.5), ui.available_width());
            ui.label(
                RichText::new(wrapped)
                    .font(style::medium(11.5))
                    .color(style::TEXT_DIM),
            );
        }
        ChatWidget::Image { title, path, alt } => {
            ui.add_space(6.0);
            if !title.is_empty() {
                ui.label(
                    RichText::new(title)
                        .font(style::medium(11.5))
                        .color(style::TEXT),
                );
            }
            let response = render_cached_image(ui, state, path, instance_id, alt, 280.0);
            if response.clicked() {
                actions.push(ChatAction {
                    id: format!("open:{path}"),
                    label: "Открыть".to_owned(),
                    kind: ChatActionKind::OpenPath { path: path.clone() },
                });
            }
        }
        ChatWidget::Comparison {
            title,
            before_path,
            after_path,
        } => {
            ui.add_space(6.0);
            ui.label(
                RichText::new(title)
                    .font(style::medium(11.5))
                    .color(style::TEXT),
            );
            for (label, path) in [("До", before_path), ("После", after_path)] {
                ui.label(
                    RichText::new(label)
                        .font(style::regular(10.5))
                        .color(style::TEXT_DIM),
                );
                let response = render_cached_image(
                    ui,
                    state,
                    path,
                    &format!("{instance_id}:{label}"),
                    label,
                    190.0,
                );
                if response.clicked() {
                    actions.push(ChatAction {
                        id: format!("open:{path}"),
                        label: "Открыть".to_owned(),
                        kind: ChatActionKind::OpenPath { path: path.clone() },
                    });
                }
            }
        }
        ChatWidget::File {
            title,
            path,
            open_label,
        } => {
            ui.add_space(6.0);
            ui.label(
                RichText::new(title)
                    .font(style::medium(11.5))
                    .color(style::TEXT),
            );
            let wrapped_path =
                wrap_text_to_width(ui, path, style::mono(10.0), ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(wrapped_path)
                        .font(style::mono(10.0))
                        .color(style::TEXT_DIM),
                )
                .wrap(),
            );
            if chat_action_button(ui, open_label).clicked() {
                actions.push(ChatAction {
                    id: format!("open:{path}"),
                    label: open_label.clone(),
                    kind: ChatActionKind::OpenPath { path: path.clone() },
                });
            }
        }
        ChatWidget::Secret {
            title,
            provider,
            configured,
        } => {
            ui.add_space(6.0);
            ui.label(
                RichText::new(title)
                    .font(style::medium(11.5))
                    .color(style::TEXT),
            );
            let input_id = format!("secret:{target_id}:{provider}");
            let input = state.secret_inputs.entry(input_id.clone()).or_default();
            ui.add(
                egui::TextEdit::singleline(input)
                    .password(true)
                    .hint_text(if *configured {
                        "••••••••••••"
                    } else {
                        "Введите новый секрет"
                    })
                    .desired_width(ui.available_width()),
            );
            let label = if *configured {
                "Заменить ключ"
            } else {
                "Сохранить ключ"
            };
            if chat_action_button(ui, label).clicked() {
                actions.push(ChatAction {
                    id: input_id,
                    label: label.to_owned(),
                    kind: ChatActionKind::SaveSecret {
                        target_id: target_id.to_owned(),
                        provider: provider.clone(),
                    },
                });
            }
        }
        ChatWidget::Actions {
            actions: widget_actions,
        } => {
            ui.add_space(7.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                for action in widget_actions {
                    if chat_action_button(ui, &action.label).clicked() {
                        actions.push(action.clone());
                    }
                }
            });
        }
    }
}

fn chat_action_button(ui: &mut Ui, label: &str) -> egui::Response {
    let text_width = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(label.to_owned(), style::medium(12.0), style::TEXT)
            .size()
            .x
    });
    let width = (text_width + 30.0)
        .clamp(96.0, 210.0)
        .min(ui.max_rect().width().max(0.0));
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(style::medium(12.0))
                .color(style::TEXT),
        )
        .min_size(Vec2::new(width, 34.0))
        .wrap_mode(egui::TextWrapMode::Wrap),
    )
}

fn render_cached_image(
    ui: &mut Ui,
    state: &mut SidebarState,
    path: &str,
    instance_id: &str,
    alt: &str,
    max_height: f32,
) -> egui::Response {
    match state.image_cache.load(ui.ctx(), path, instance_id) {
        Ok((texture, size)) => ui
            .add(
                egui::Image::new((texture.id(), size))
                    .max_width(ui.available_width())
                    .max_height(max_height)
                    .corner_radius(5.0),
            )
            .on_hover_text(alt),
        Err(error) => {
            let wrapped =
                wrap_text_to_width(ui, &error, style::regular(11.0), ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(wrapped)
                        .font(style::regular(11.0))
                        .color(style::LIVE_RED),
                )
                .wrap(),
            )
            .on_hover_text(path)
        }
    }
}

/// Возвращает высоту composer с полными кнопками, перенесёнными по строкам.
pub fn composer_height(ui: &mut Ui, voice_data: &VoicePanelData, human: bool) -> f32 {
    let available = (ui.available_width() - 48.0).max(0.0);
    let [pause, talk, send] = footer_widths(ui, voice_data, human);
    let rows = footer_row_count(available, pause, talk, send);
    super::process::COMPOSER_HEIGHT + (rows.saturating_sub(1) as f32) * 36.0
}

fn footer_widths(ui: &mut Ui, voice_data: &VoicePanelData, human: bool) -> [f32; 3] {
    let talk_label = if human {
        "Ответ человека"
    } else if voice_data.button_status == "Выключена" {
        "Разговор"
    } else {
        &voice_data.button_status
    };
    [
        text_width(ui, "Пауза", style::medium(12.0)) + 37.0,
        text_width(ui, talk_label, style::medium(12.0)) + 37.0,
        text_width(ui, "Отправить", style::medium(12.0)) + 37.0,
    ]
}

fn footer_row_count(width: f32, pause: f32, talk: f32, send: f32) -> usize {
    const GAP: f32 = 8.0;
    const OUTER: f32 = 4.0;
    let available = (width - OUTER).max(0.0);
    let mut rows = 1;
    let mut line_width = 0.0;
    for button_width in [pause, talk, send] {
        let needed = if line_width > 0.0 {
            line_width + GAP + button_width
        } else {
            button_width
        };
        if line_width > 0.0 && needed > available {
            rows += 1;
            line_width = button_width;
        } else {
            line_width = needed;
        }
    }
    rows
}

fn footer_height_for(ui: &mut Ui, voice_data: &VoicePanelData, human: bool) -> f32 {
    let [pause, talk, send] = footer_widths(ui, voice_data, human);
    let rows = footer_row_count(ui.available_width(), pause, talk, send);
    rows as f32 * 28.0 + rows.saturating_sub(1) as f32 * 8.0
}

/// Возвращает действия composer наружу, где Поли получает реальный текстовый запрос.
pub fn render_composer(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
    voice_data: &VoicePanelData,
) -> ComposerAction {
    let human = target.kind != SidebarTargetKind::Poly
        && state.node_entity(&target.id) == super::state::NodeEntityKind::Human;
    let outgoing = state.outgoing_target.is_some();
    let mut attach_files = false;
    let wrap = Frame::new()
        .fill(style::BG)
        .inner_margin(Margin {
            left: 14,
            top: 10,
            right: 14,
            bottom: 24,
        })
        .show(ui, |ui| {
            let mut send = false;
            let composer = Frame::new()
                .fill(style::INPUT_BG)
                .stroke(Stroke::new(1.0, style::BORDER))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin {
                    left: 10,
                    top: 8,
                    right: 10,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    if target.kind != SidebarTargetKind::Poly {
                        ui.horizontal(|ui| {
                            if !state.pending_attachments.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "Вложений: {}",
                                        state.pending_attachments.len()
                                    ))
                                    .font(style::regular(11.0))
                                    .color(style::TEXT_DIM),
                                );
                                if ui.small_button("Очистить").clicked() {
                                    state.pending_attachments.clear();
                                }
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Файл").clicked() {
                                    attach_files = true;
                                }
                            });
                        });
                    }
                    let input = ui.add_sized(
                        Vec2::new(ui.available_width(), 44.0),
                        TextEdit::multiline(&mut state.composer)
                            .id(egui::Id::new((
                                "workspace_composer_input",
                                target.id.as_str(),
                            )))
                            .frame(Frame::NONE)
                            .font(style::regular(12.5))
                            .text_color(style::TEXT)
                            .desired_width(ui.available_width())
                            .hint_text(
                                RichText::new(if outgoing {
                                    "Сообщение дочернему узлу от этого Отдела...".to_owned()
                                } else if human {
                                    "Написать человеку...".to_owned()
                                } else {
                                    target.composer_hint()
                                })
                                .font(style::regular(12.5))
                                .color(style::TEXT_DIM),
                            ),
                    );
                    send |= input.has_focus()
                        && ui
                            .input(|event| event.key_pressed(Key::Enter) && !event.modifiers.shift);
                    let footer_height = footer_height_for(ui, voice_data, human);
                    let (footer, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), footer_height),
                        Sense::hover(),
                    );
                    let actions = render_footer(ui, footer, voice_data, human);
                    send |= actions.send;
                    (input, actions)
                });
            if composer.inner.0.has_focus() {
                ui.painter().rect_stroke(
                    composer.response.rect,
                    CornerRadius::same(6),
                    Stroke::new(1.0, style::BORDER_FOCUS),
                    StrokeKind::Inside,
                );
            }
            (send, composer.inner.1)
        });
    ui.painter().line_segment(
        [
            wrap.response.rect.left_top(),
            wrap.response.rect.right_top(),
        ],
        Stroke::new(1.0, style::SECTION_BORDER),
    );
    let mut action = wrap.inner.1;
    action.send = wrap.inner.0;
    action.attach_files = attach_files;
    action.widget_actions = Vec::new();
    action
}

fn render_footer(
    ui: &mut Ui,
    rect: Rect,
    voice_data: &VoicePanelData,
    human: bool,
) -> ComposerAction {
    let talk_label = if human {
        "Ответ человека".to_owned()
    } else if voice_data.button_status == "Выключена" {
        "Разговор".to_owned()
    } else {
        voice_data.button_status.clone()
    };
    let [pause_width, talk_width, send_width] = footer_widths(ui, voice_data, human);
    let rows = footer_row_count(rect.width(), pause_width, talk_width, send_width);
    if rows > 1 {
        let mut action = ComposerAction::default();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            for (id, label, icon, width) in [
                ("pause", "Пауза", "pause", pause_width),
                (
                    "talk",
                    talk_label.as_str(),
                    if human { "user" } else { "mic" },
                    talk_width,
                ),
                ("send", "Отправить", "send-horizontal", send_width),
            ] {
                let (button_rect, _) =
                    ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
                let response = secondary_button(ui, button_rect, id, label, icon);
                match id {
                    "pause" => {
                        action.pause |= response.clicked();
                        action.single_cycle |= response.secondary_clicked();
                    }
                    "talk" => {
                        if human {
                            action.human_reply |= response.clicked();
                        } else {
                            action.talk |= response.clicked();
                        }
                    }
                    "send" => action.send |= response.clicked(),
                    _ => {}
                }
            }
        });
        return action;
    }
    let [pause_rect, talk_rect, send_rect] =
        footer_button_rects(rect, pause_width, talk_width, send_width);

    let pause = secondary_button(ui, pause_rect, "pause", "Пауза", "pause")
        .on_hover_text("Пауза или продолжение. ПКМ на паузе — один цикл");
    let talk = secondary_button(
        ui,
        talk_rect,
        "talk",
        &talk_label,
        if human { "user" } else { "mic" },
    );
    let send = secondary_button(ui, send_rect, "send", "Отправить", "send-horizontal");
    ComposerAction {
        send: send.clicked(),
        attach_files: false,
        human_reply: human && talk.clicked(),
        talk: !human && talk.clicked(),
        pause: pause.clicked(),
        single_cycle: pause.secondary_clicked(),
        write_to_child: None,
        clear_outgoing: false,
        description_save: None,
        widget_actions: Vec::new(),
        open_session: None,
    }
}

/// Сохраняет промежутки 8 px, сжимая сами кнопки при недостатке ширины.
fn footer_button_rects(rect: Rect, pause: f32, talk: f32, send: f32) -> [Rect; 3] {
    const GAP: f32 = 8.0;
    const OUTER: f32 = 4.0;
    let total = pause + talk + send;
    let available = (rect.width() - OUTER - GAP * 2.0).max(0.0);
    let pause_width = pause.max(28.0);
    let talk_width = talk.max(28.0);
    let send_width = send.max(28.0);
    let used = pause_width + talk_width + send_width + GAP * 2.0;
    let mut x = if total <= available {
        rect.right() - used
    } else {
        rect.left() + OUTER
    };
    let pause_rect = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(pause_width, 28.0));
    x = pause_rect.right() + GAP;
    let talk_rect = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(talk_width, 28.0));
    x = talk_rect.right() + GAP;
    let send_rect = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(send_width, 28.0));
    [pause_rect, talk_rect, send_rect]
}

fn secondary_button(ui: &mut Ui, rect: Rect, id: &str, label: &str, icon: &str) -> Response {
    let response = ui.interact(
        rect,
        egui::Id::new(("workspace_composer_button", id)),
        Sense::click(),
    );
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let content_color = if hovered {
        style::TEXT
    } else {
        style::TEXT_SECONDARY
    };
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(4),
        if hovered {
            style::PAUSE_HOVER_BG
        } else {
            style::PAUSE_BG
        },
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(
            1.0,
            if hovered {
                style::BORDER_HOVER
            } else {
                style::BORDER
            },
        ),
        StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        Vec2::splat(12.0),
    );
    if icon == "pause" {
        for x in [icon_rect.left() + 2.0, icon_rect.right() - 4.0] {
            ui.painter().rect_filled(
                Rect::from_min_size(egui::pos2(x, icon_rect.top() + 1.0), Vec2::new(2.5, 10.0)),
                CornerRadius::same(1),
                content_color,
            );
        }
    } else {
        style::paint_icon(ui, icon_rect, icon, content_color);
    }
    text::paint_single_line(
        ui,
        Rect::from_min_max(
            egui::pos2(icon_rect.right() + 5.0, rect.top()),
            rect.max - Vec2::new(10.0, 0.0),
        ),
        label,
        style::medium(12.0),
        content_color,
    );
    response
}

fn text_width(ui: &mut Ui, value: &str, font: FontId) -> f32 {
    ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(value.to_owned(), font, style::TEXT)
            .size()
            .x
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_footer_wraps_whole_buttons_without_shrinking() {
        let rows = footer_row_count(200.0, 90.0, 100.0, 95.0);
        assert_eq!(rows, 3);
        assert_eq!(footer_row_count(500.0, 70.0, 90.0, 90.0), 1);
    }

    #[test]
    fn wide_footer_keeps_buttons_right_aligned() {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(500.0, 28.0));
        let [pause, talk, send] = footer_button_rects(rect, 70.0, 90.0, 90.0);
        assert_eq!(send.right(), rect.right());
        assert_eq!(talk.left() - pause.right(), 8.0);
        assert_eq!(send.left() - talk.right(), 8.0);
    }

    #[test]
    fn chat_action_buttons_stay_horizontal_without_text_wrap() {
        let context = egui::Context::default();
        let mut rectangles = Vec::new();
        let mut output = context.run_ui(egui::RawInput::default(), |context| {
            egui::CentralPanel::default().show(context, |ui| {
                ui.horizontal(|ui| {
                    rectangles.push(chat_action_button(ui, "Провести экскурсию").rect);
                    rectangles.push(chat_action_button(ui, "Запустить").rect);
                });
            });
        });
        output.textures_delta.clear();
        assert_eq!(rectangles.len(), 2);
        assert!(rectangles[0].right() <= rectangles[1].left());
        assert_eq!(rectangles[0].height(), 34.0);
        assert!(rectangles.iter().all(|rect| rect.width() >= 96.0));
    }

    #[test]
    fn composer_buttons_keep_full_size_at_multiple_widths() {
        for width in [280.0, 400.0, 640.0] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            let target = SidebarTarget::poly();
            let voice_data = crate::app::voice::VoicePanelData {
                working: false,
                status_title: String::new(),
                button_status: "Начать разговор".to_owned(),
            };
            let mut clip = Rect::NOTHING;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(width, 600.0), |ui| {
                        clip = ui.clip_rect();
                        let _ = render_composer(ui, &mut state, &target, &voice_data);
                    });
                });
            });
            output.textures_delta.clear();
            for id in ["pause", "talk", "send"] {
                let response = context
                    .read_response(egui::Id::new(("workspace_composer_button", id)))
                    .unwrap_or_else(|| panic!("missing {id} at width {width}"));
                assert!(
                    response.rect.width() >= 60.0,
                    "{id} too narrow at {width}: {:?}",
                    response.rect
                );
                assert_eq!(response.rect.height(), 28.0);
                assert!(
                    response.rect.right() <= clip.right() + 0.1,
                    "{id} escaped right at {width}: {:?} / {clip:?}",
                    response.rect
                );
                assert!(
                    response.rect.bottom() <= clip.bottom() + 0.1,
                    "{id} escaped bottom at {width}: {:?} / {clip:?}",
                    response.rect
                );
            }
        }
    }

    #[test]
    fn composer_input_stays_inside_sidebar_at_multiple_widths() {
        let mut previous_input_width = 0.0;
        for width in [280.0, 400.0, 640.0] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            let target = SidebarTarget::poly();
            let voice_data = crate::app::voice::VoicePanelData {
                working: false,
                status_title: String::new(),
                button_status: "Начать разговор".to_owned(),
            };
            let mut clip = Rect::NOTHING;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(width, 600.0), |ui| {
                        clip = ui.clip_rect();
                        let _ = render_composer(ui, &mut state, &target, &voice_data);
                    });
                });
            });
            output.textures_delta.clear();
            let input = context
                .read_response(egui::Id::new((
                    "workspace_composer_input",
                    target.id.as_str(),
                )))
                .expect("composer input response");
            assert!(
                input.rect.left() >= clip.left() - 0.1,
                "input escaped left at {width}: {:?} / {clip:?}",
                input.rect
            );
            assert!(
                input.rect.right() <= clip.right() + 0.1,
                "input escaped right at {width}: {:?} / {clip:?}",
                input.rect
            );
            assert!(
                input.rect.width() > previous_input_width,
                "input did not grow with sidebar width {width}: {:?}",
                input.rect
            );
            previous_input_width = input.rect.width();
        }
    }

    #[test]
    fn message_widgets_stack_below_text_and_stay_inside_sidebar() {
        let message = SidebarMessage {
            role: MessageRole::Agent,
            text: "Длинное сообщение Поли, которое должно перенестись на несколько строк в узком сайдбаре.".to_owned(),
            time: "сейчас".to_owned(),
            event_id: Some("layout-regression".to_owned()),
            source_id: None,
            source_name: None,
            hop: 0,
            session_id: None,
            widgets: vec![ChatWidget::Actions {
                actions: vec![
                    ChatAction {
                        id: "tour".to_owned(),
                        label: "Провести экскурсию".to_owned(),
                        kind: ChatActionKind::TourEnterprise {
                            enterprise_id: "enterprise".to_owned(),
                        },
                    },
                    ChatAction {
                        id: "start".to_owned(),
                        label: "Запустить".to_owned(),
                        kind: ChatActionKind::StartEnterprise {
                            enterprise_id: "enterprise".to_owned(),
                        },
                    },
                ],
            }],
        };
        for width in [260.0, 400.0, 640.0] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            let mut actions = Vec::new();
            let mut bubble = Rect::NOTHING;
            let mut clip = Rect::NOTHING;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(width, 600.0), |ui| {
                        clip = ui.clip_rect();
                        bubble =
                            render_message(ui, &mut state, "agent-poly", &message, 0, &mut actions);
                    });
                });
            });
            let mut message_position = None;
            let mut widget_positions = Vec::new();
            for clipped in &output.shapes {
                let egui::Shape::Text(text) = &clipped.shape else {
                    continue;
                };
                let content = text.galley.text();
                if content.contains("Длинное сообщение Поли") {
                    message_position = Some((text.pos.y, text.galley.size().y));
                } else if content.contains("Провести экскурсию") || content.contains("Запустить")
                {
                    let size = text.galley.size();
                    widget_positions.push((text.pos.y, text.pos.x + size.x));
                }
            }
            output.textures_delta.clear();
            assert!(
                bubble.left() >= clip.left() - 0.1,
                "bubble escaped left at {width}: {bubble:?} / {clip:?}"
            );
            assert!(
                bubble.right() <= clip.right() + 0.1,
                "bubble escaped right at {width}: {bubble:?} / {clip:?}"
            );
            let (message_top, message_height) =
                message_position.unwrap_or_else(|| panic!("message text at {width}"));
            assert_eq!(widget_positions.len(), 2, "widget positions at {width}");
            if width == 260.0 {
                assert!(
                    widget_positions[1].0 > widget_positions[0].0,
                    "action buttons did not wrap at narrow width: {widget_positions:?}"
                );
            }
            for (widget_top, widget_right) in widget_positions {
                assert!(
                    widget_top >= message_top + message_height - 0.1,
                    "widget is not below message at {width}: {widget_top} / {message_top} + {message_height}"
                );
                assert!(
                    widget_right <= clip.right() + 0.1,
                    "widget text escaped right at {width}: {widget_right} / {clip:?}"
                );
            }
        }
    }

    #[test]
    fn user_bubbles_stay_inside_sidebar_at_multiple_widths() {
        let message = SidebarMessage {
            role: MessageRole::User,
            text: "C:\\Users\\andre\\Desktop\\Фабрика кристаллов\\232\\916\\run-000018\\crystal.png — длинное сообщение пользователя".to_owned(),
            time: "сейчас".to_owned(),
            event_id: None,
            widgets: Vec::new(),
            source_id: None,
            source_name: None,
            hop: 0,
            session_id: None,
        };
        for width in [260.0, 400.0, 640.0] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            let mut actions = Vec::new();
            let mut bubble = Rect::NOTHING;
            let mut clip = Rect::NOTHING;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(width, 600.0), |ui| {
                        clip = ui.clip_rect();
                        bubble =
                            render_message(ui, &mut state, "agent-poly", &message, 0, &mut actions);
                    });
                });
            });
            output.textures_delta.clear();
            assert!(
                bubble.left() >= clip.left(),
                "bubble escaped left at {width}: {bubble:?} / {clip:?}"
            );
            assert!(
                bubble.right() <= clip.right() + 0.1,
                "bubble escaped right at {width}: {bubble:?} / {clip:?}"
            );
        }
    }

    #[test]
    fn long_path_wraps_without_losing_characters() {
        let context = egui::Context::default();
        let path =
            "C:\\Users\\andre\\Desktop\\Фабрика кристаллов\\232\\916\\run-000018\\crystal.png";
        let mut wrapped = String::new();
        let mut output = context.run_ui(egui::RawInput::default(), |context| {
            egui::CentralPanel::default().show(context, |ui| {
                wrapped = wrap_text_to_width(ui, path, style::mono(10.0), 80.0);
            });
        });
        output.textures_delta.clear();
        assert!(wrapped.contains('\n'));
        assert_eq!(wrapped.replace('\n', ""), path);
    }

    #[test]
    fn identical_widgets_get_unique_instance_ids() {
        let first = widget_instance_id("agent-poly", Some("event"), 0, 0);
        let second = widget_instance_id("agent-poly", Some("event"), 1, 0);
        assert_ne!(first, second);
        assert_ne!(first, widget_instance_id("agent-poly", Some("event"), 0, 1));
    }
}

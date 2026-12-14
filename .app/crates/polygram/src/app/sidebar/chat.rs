//! Сообщения выбранного чата и нижнее поле ввода из референса.

use egui::{
    Align, CornerRadius, CursorIcon, FontId, Frame, Key, Label, Layout, Margin, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};

use super::{
    model::SidebarTarget,
    state::{MessageRole, SidebarMessage, SidebarState},
    style, text,
};

pub fn render_messages(ui: &mut Ui, state: &SidebarState, target_id: &str) {
    let Some(messages) = state.chats.get(target_id) else {
        return;
    };
    for message in messages {
        render_message(ui, message);
    }
}

fn render_message(ui: &mut Ui, message: &SidebarMessage) {
    let user = message.role == MessageRole::User;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let layout = if user {
            Layout::right_to_left(Align::Min)
        } else {
            Layout::left_to_right(Align::Min)
        };
        ui.with_layout(layout, |ui| {
            ui.set_max_width(ui.available_width() * 0.86);
            Frame::new()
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
                    ui.add(
                        Label::new(
                            RichText::new(&message.text)
                                .font(style::regular(12.5))
                                .line_height(Some(18.125))
                                .color(if user { style::TEXT } else { style::AGENT_TEXT }),
                        )
                        .wrap(),
                    );
                });
        });
        ui.with_layout(layout, |ui| {
            ui.label(
                RichText::new(&message.time)
                    .font(style::mono(10.0))
                    .color(style::TEXT_DIM),
            );
        });
    });
}

/// Отправить сообщение; вернуть `true` при нажатии «Разговор».
pub fn render_composer(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
    voice_active: bool,
) -> bool {
    let wrap = Frame::new()
        .fill(style::BG)
        .inner_margin(Margin {
            left: 14,
            top: 10,
            right: 14,
            bottom: 14,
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
                    let input = ui.add_sized(
                        Vec2::new(ui.available_width(), 36.0),
                        TextEdit::multiline(&mut state.composer)
                            .frame(Frame::NONE)
                            .font(style::regular(12.5))
                            .text_color(style::TEXT)
                            .desired_width(f32::INFINITY)
                            .hint_text(
                                RichText::new(target.composer_hint())
                                    .font(style::regular(12.5))
                                    .color(style::TEXT_DIM),
                            ),
                    );
                    send |= input.has_focus()
                        && ui
                            .input(|event| event.key_pressed(Key::Enter) && !event.modifiers.shift);
                    let (footer, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
                    let actions = render_footer(ui, footer, voice_active);
                    send |= actions.send;
                    (input, actions.talk)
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
    if wrap.inner.0 {
        state.send_message(&target.id, &target.name);
    }
    wrap.inner.1
}

#[derive(Clone, Copy, Default)]
struct FooterActions {
    send: bool,
    talk: bool,
}

fn render_footer(ui: &mut Ui, rect: Rect, voice_active: bool) -> FooterActions {
    let send_width = text_width(ui, "Отправить", style::semibold(12.0)) + 24.0;
    let talk_width = text_width(ui, "Разговор", style::medium(12.0)) + 12.0 + 5.0 + 20.0;
    let pause_width = text_width(ui, "Пауза", style::medium(12.0)) + 12.0 + 5.0 + 20.0;
    let send_rect = Rect::from_min_size(
        egui::pos2(rect.right() - send_width, rect.top()),
        Vec2::new(send_width, 28.0),
    );
    let talk_rect = Rect::from_min_size(
        egui::pos2(send_rect.left() - 8.0 - talk_width, rect.top()),
        Vec2::new(talk_width, 28.0),
    );
    let pause_rect = Rect::from_min_size(
        egui::pos2(talk_rect.left() - 8.0 - pause_width, rect.top()),
        Vec2::new(pause_width, 28.0),
    );

    secondary_button(ui, pause_rect, "Пауза", "pause", false);
    let talk = secondary_button(ui, talk_rect, "Разговор", "mic", voice_active);
    talk.clone().on_hover_text(if voice_active {
        "Остановить разговор с Поли"
    } else {
        "Начать разговор Gemini Live с Поли"
    });

    let send = ui.interact(
        send_rect,
        ui.scope_id().with("sidebar_send"),
        Sense::click(),
    );
    if send.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(
        send_rect,
        CornerRadius::same(4),
        if send.hovered() {
            style::ACCENT_HOVER
        } else {
            style::TEXT
        },
    );
    ui.painter().rect_stroke(
        send_rect,
        CornerRadius::same(4),
        Stroke::new(1.0, style::TEXT),
        StrokeKind::Inside,
    );
    text::paint_single_line(ui, send_rect, "Отправить", style::semibold(12.0), style::BG);
    FooterActions {
        send: send.clicked(),
        talk: talk.clicked(),
    }
}

fn secondary_button(ui: &mut Ui, rect: Rect, label: &str, icon: &str, active: bool) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let content_color = if active {
        style::GREEN
    } else if hovered {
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
            if active {
                style::GREEN
            } else if hovered {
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

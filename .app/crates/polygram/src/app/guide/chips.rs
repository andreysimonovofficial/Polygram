//! Готовые вопросы над полем ввода Поли и карточка изменённой настройки.

use egui::{Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

use super::{color, reply, Ask, Change, Setting, Stage};
use crate::app::controls::{main_button, plain_button};
use crate::app::sidebar::state::{ChatAction, ChatActionKind};
use crate::app::sidebar::style;

const HEIGHT: f32 = 28.0;
const GAP: f32 = 8.0;
const SIDE: f32 = 14.0;

fn width(ui: &Ui, text: &str) -> f32 {
    let text = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), style::regular(12.0), Color32::WHITE)
            .size()
            .x
    });
    text + 38.0
}

/// Сколько места займут вопросы: лента сообщений кончается над ними.
pub(crate) fn height(ui: &Ui, questions: &[(String, bool)]) -> f32 {
    if questions.is_empty() {
        return 0.0;
    }
    let room = ui.available_width() - 2.0 * SIDE;
    let (mut rows, mut taken) = (1, 0.0);
    for (text, _) in questions {
        let need = width(ui, text).min(room);
        if taken > 0.0 && taken + GAP + need > room {
            rows += 1;
            taken = need;
        } else {
            taken += need + if taken > 0.0 { GAP } else { 0.0 };
        }
    }
    rows as f32 * (HEIGHT + GAP) + 4.0
}

pub(crate) fn show(ui: &mut Ui, questions: &[(String, bool)]) -> Option<ChatAction> {
    let mut chosen = None;
    if questions.is_empty() {
        return None;
    }
    Frame::new()
        .inner_margin(Margin {
            left: SIDE as i8,
            right: SIDE as i8,
            top: 0,
            bottom: 4,
        })
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(GAP);
                let room = ui.available_width();
                for (text, asked) in questions {
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(width(ui, text).min(room), HEIGHT),
                        Sense::click(),
                    );
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let fill = if response.hovered() {
                        style::HOVER_BG
                    } else {
                        style::INPUT_BG
                    };
                    ui.painter().rect(
                        rect,
                        CornerRadius::same(14),
                        fill,
                        Stroke::new(1.0, style::BORDER),
                        StrokeKind::Inside,
                    );
                    let color = if *asked {
                        style::TEXT_DIM
                    } else {
                        style::TEXT_SECONDARY
                    };
                    let icon = egui::Rect::from_center_size(
                        rect.left_center() + egui::vec2(17.0, 0.0),
                        Vec2::splat(13.0),
                    );
                    style::paint_icon(
                        ui,
                        icon,
                        if *asked { "check" } else { "message-circle" },
                        color,
                    );
                    let words = egui::Rect::from_min_max(
                        egui::pos2(rect.left() + 28.0, rect.top()),
                        rect.right_bottom() - egui::vec2(8.0, 0.0),
                    );
                    crate::app::sidebar::text::paint_single_line(
                        ui,
                        words,
                        text,
                        style::regular(12.0),
                        color,
                    );
                    if response.clicked() {
                        chosen = Some(reply(text, Ask::Question(text.clone())));
                    }
                }
            });
        });
    chosen
}

/// Приветствие в пустом чате: в переписку оно не записывается.
pub(crate) const HELLO: &str = super::answers::HELLO;

fn value(ui: &mut Ui, setting: Setting, label: &str, code: &str, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(54.0, 18.0), Sense::hover());
        crate::app::sidebar::text::paint_single_line(
            ui,
            rect,
            label,
            style::regular(12.0),
            style::TEXT_DIM,
        );
        if setting == Setting::MapBackground {
            let [red, green, blue] = color(code).unwrap_or([6, 6, 6]);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
            ui.painter().rect(
                rect,
                CornerRadius::same(4),
                Color32::from_rgb(red, green, blue),
                Stroke::new(1.0, style::BORDER_HOVER),
                StrokeKind::Inside,
            );
        }
        ui.add(
            egui::Label::new(
                RichText::new(text)
                    .font(style::medium(12.0))
                    .color(style::TEXT),
            )
            .wrap(),
        );
    });
}

/// Карточка «было и стало».
pub(crate) fn render_change(
    ui: &mut Ui,
    change: &Change,
    stale: bool,
    actions: &mut Vec<ChatAction>,
) {
    let asked = matches!(change.stage, Stage::Asked | Stage::Declined);
    ui.add_space(8.0);
    Frame::new()
        .fill(style::BG)
        .stroke(Stroke::new(1.0, style::BORDER))
        .corner_radius(8)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(240.0_f32.min(ui.available_width()));
            ui.add(
                egui::Label::new(
                    RichText::new(&change.title)
                        .font(style::semibold(12.0))
                        .color(style::TEXT),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            value(
                ui,
                change.setting,
                if asked { "Сейчас" } else { "Было" },
                &change.from,
                &change.from_text,
            );
            value(
                ui,
                change.setting,
                if asked { "Будет" } else { "Стало" },
                &change.to,
                &change.to_text,
            );
        });
    let mut push = |label: &str, kind| {
        actions.push(ChatAction {
            id: format!("{}:{label}", change.id),
            label: label.to_owned(),
            kind,
        })
    };
    let id = change.id.clone();
    match change.stage {
        Stage::Asked => {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if main_button(ui, change.yes(), true) {
                    push(
                        change.yes(),
                        ChatActionKind::AnswerChange {
                            id: id.clone(),
                            yes: true,
                        },
                    );
                }
                if plain_button(ui, change.no()) {
                    push(change.no(), ChatActionKind::AnswerChange { id, yes: false });
                }
            });
        }
        Stage::Done if stale => {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Потом значение изменили в настройках.")
                    .font(style::regular(12.0))
                    .color(style::TEXT_DIM),
            );
        }
        Stage::Done => {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if plain_button(ui, "Вернуть") {
                    push("Вернуть", ChatActionKind::UndoChange { id });
                }
                if plain_button(ui, "Показать, где") {
                    push(
                        "Показать, где",
                        ChatActionKind::Guide(Ask::Show(change.place())),
                    );
                }
            });
        }
        Stage::Declined | Stage::Returned => {}
    }
}

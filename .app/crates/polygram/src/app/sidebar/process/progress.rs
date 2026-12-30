//! Что происходит с работой узла прямо сейчас.

use super::*;

/// Когда Процесс начнёт сам и кнопки для этого.
pub(super) fn render_run_line(ui: &mut Ui, line: &RunLine, target_id: &str) -> Option<ChatAction> {
    let start = |label: &str| {
        (
            label.to_owned(),
            ChatActionKind::RetryProcess {
                process_id: target_id.to_owned(),
            },
        )
    };
    let pause = |label: &str| {
        (
            label.to_owned(),
            ChatActionKind::TogglePause {
                target_id: target_id.to_owned(),
            },
        )
    };
    let buttons = match line.state {
        RunState::Waiting => vec![start("Запустить"), pause("Пауза")],
        RunState::Paused => vec![pause("Продолжить"), start("Запустить один раз")],
        RunState::PausedAbove => vec![start("Запустить один раз")],
        RunState::Failed => vec![start("Повторить"), pause("Пауза")],
        RunState::Working | RunState::NoResult => Vec::new(),
    };
    let mut pressed = None;
    let card = Frame::new()
        .fill(style::INPUT_BG)
        .stroke(egui::Stroke::new(1.0, style::BORDER))
        .corner_radius(8.0)
        .inner_margin(Margin::same(12));
    Frame::new()
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            card.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(&line.text)
                            .font(style::regular(14.0))
                            .color(style::TEXT_SECONDARY),
                    )
                    .wrap(),
                );
                if buttons.is_empty() {
                    return;
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(crate::app::controls::GAP);
                    for (label, kind) in buttons {
                        let icon = match kind {
                            ChatActionKind::RetryProcess { .. } => egui_lucide::Lucide::Play,
                            _ if label == "Пауза" => egui_lucide::Lucide::Pause,
                            _ => egui_lucide::Lucide::StepForward,
                        };
                        if crate::app::controls::button(ui, Some(icon), &label).clicked() {
                            pressed = Some(ChatAction {
                                id: format!("run:{target_id}:{label}"),
                                label,
                                kind,
                            });
                        }
                    }
                });
            });
        });
    pressed
}

/// Единственная живая строка статуса под перепиской.
pub(super) fn render_live_line(ui: &mut Ui, value: &str) -> Response {
    ui.label(
        RichText::new(value)
            .font(style::regular(12.0))
            .color(style::TEXT_MUTED),
    )
}

/// Одна красная строка, если кто-то из прямых детей ждёт. Остальные состояния в чат не выводятся.
pub(super) fn render_waiting(ui: &mut Ui, children: &[SupervisorChild]) {
    let Some(line) = waiting_line(children) else {
        return;
    };
    Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 0,
            right: 16,
            bottom: 8,
        })
        .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
            text::paint_single_line(
                ui,
                rect,
                &line,
                style::regular(12.0),
                Theme::dark().status_deficit,
            );
            response.on_hover_text(line);
        });
}

pub(super) fn waiting_line(children: &[SupervisorChild]) -> Option<String> {
    let names: Vec<String> = children
        .iter()
        .filter(|child| child.waiting)
        .map(|child| format!("«{}»", child.name))
        .collect();
    match names.len() {
        0 => None,
        1 => Some(format!("{} ждёт", names[0])),
        _ => Some(format!("{} ждут", names.join(", "))),
    }
}

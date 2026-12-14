//! Раскрываемые блоки активного выполнения и его доказательства.

use egui::{CornerRadius, CursorIcon, Frame, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};

use super::{
    evidence::{self, Evidence},
    state::SidebarState,
    style, text,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionLine {
    pub time: String,
    pub message: String,
}

pub fn render(
    ui: &mut Ui,
    state: &mut SidebarState,
    lines: &[ExecutionLine],
    current_evidence: Option<&Evidence>,
) {
    render_step(
        ui,
        "execution",
        "brain",
        "Выполнение",
        &mut state.execution_open,
        |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            if lines.is_empty() {
                ui.label(
                    RichText::new("Агент выполняет работу…")
                        .font(style::regular(12.0))
                        .italics()
                        .line_height(Some(17.4))
                        .color(style::TEXT_MUTED),
                );
            } else {
                ui.spacing_mut().item_spacing.y = 4.0;
                for line in lines {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        Frame::new()
                            .fill(style::INPUT_BG)
                            .corner_radius(CornerRadius::same(3))
                            .inner_margin(Margin {
                                left: 5,
                                top: 1,
                                right: 5,
                                bottom: 1,
                            })
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&line.time)
                                        .font(style::mono(11.0))
                                        .color(style::TEXT_SECONDARY),
                                );
                            });
                        ui.label(
                            RichText::new(format!("— {}", line.message))
                                .font(style::regular(12.0))
                                .italics()
                                .line_height(Some(17.4))
                                .color(style::TEXT_MUTED),
                        );
                    });
                }
            }
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.5, style::GREEN);
                ui.label(
                    RichText::new("Агент выполняет работу")
                        .font(style::semibold(12.0))
                        .color(style::TEXT),
                );
            });
        },
    );

    render_step(
        ui,
        "proof",
        "circle-check",
        "Доказательство выполнения",
        &mut state.proof_open,
        |ui| evidence::render(ui, current_evidence),
    );
}

fn render_step(
    ui: &mut Ui,
    id: &str,
    icon: &str,
    title: &str,
    open: &mut bool,
    content: impl FnOnce(&mut Ui),
) {
    let (toggle_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    let response = ui.interact(toggle_rect, ui.scope_id().with(id), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(toggle_rect, CornerRadius::same(4), style::STEP_HOVER_BG);
    }
    style::paint_icon(
        ui,
        Rect::from_center_size(
            egui::pos2(toggle_rect.left() + 13.0, toggle_rect.center().y),
            Vec2::splat(14.0),
        ),
        icon,
        style::TEXT_DIM,
    );
    text::paint_single_line(
        ui,
        Rect::from_min_max(
            egui::pos2(toggle_rect.left() + 27.0, toggle_rect.top()),
            egui::pos2(toggle_rect.right() - 27.0, toggle_rect.bottom()),
        ),
        title,
        style::medium(12.5),
        if response.hovered() {
            style::AGENT_TEXT
        } else {
            style::TEXT_SECONDARY
        },
    );
    style::paint_icon(
        ui,
        Rect::from_center_size(
            egui::pos2(toggle_rect.right() - 13.0, toggle_rect.center().y),
            Vec2::splat(14.0),
        ),
        if *open {
            "chevron-down"
        } else {
            "chevron-right"
        },
        style::TEXT_DIM,
    );
    if response.clicked() {
        *open = !*open;
    }
    if *open {
        let log = Frame::new()
            .fill(style::LOG_BG)
            .corner_radius(CornerRadius {
                nw: 0,
                ne: 4,
                sw: 0,
                se: 4,
            })
            .inner_margin(Margin {
                left: 11,
                top: 9,
                right: 11,
                bottom: 9,
            })
            .outer_margin(Margin {
                left: 10,
                top: 4,
                right: 0,
                bottom: 2,
            })
            .show(ui, content);
        ui.painter().line_segment(
            [
                log.response.rect.left_top(),
                log.response.rect.left_bottom(),
            ],
            Stroke::new(2.0, style::BORDER),
        );
    }
}

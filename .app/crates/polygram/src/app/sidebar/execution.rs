//! Раскрываемые блоки выполнения и доказательства выбранного Процесса.

use std::time::Duration;

use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Frame, Margin, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use polygram_core::ObjectGeom;

use super::{state::SidebarState, style, text};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionLine {
    pub time: String,
    pub message: String,
}

pub fn render(
    ui: &mut Ui,
    state: &mut SidebarState,
    object: &ObjectGeom,
    lines: &[ExecutionLine],
    request_satisfied: bool,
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
                    RichText::new("События выполнения ещё не записаны.")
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
                ui.painter().circle_filled(
                    dot_rect.center(),
                    3.5,
                    if request_satisfied {
                        style::GREEN
                    } else {
                        style::TEXT_DIM
                    },
                );
                ui.label(
                    RichText::new(if request_satisfied {
                        "Процесс выполняется"
                    } else {
                        "Ожидается удовлетворение Запроса"
                    })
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
        |ui| render_proof(ui, object),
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
            egui::pos2(toggle_rect.left() + 6.0 + 7.0, toggle_rect.center().y),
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
            egui::pos2(toggle_rect.right() - 6.0 - 7.0, toggle_rect.center().y),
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

fn render_proof(ui: &mut Ui, object: &ObjectGeom) {
    let width = ui.available_width();
    let (card, _) = ui.allocate_exact_size(Vec2::new(width, width * 9.0 / 16.0), Sense::hover());
    ui.painter()
        .rect_filled(card, CornerRadius::same(6), style::PROOF_BG);
    let image = egui::Image::from_bytes(
        "proof-reference.jpg",
        include_bytes!("../../../assets/proof-reference.jpg"),
    )
    .fit_to_exact_size(card.size());
    image.paint_at(ui, card);

    let live_text = "ПРЯМОЙ ЭФИР";
    let live_width = badge_width(ui, live_text, style::mono_medium(10.0), true);
    render_badge(
        ui,
        Rect::from_min_size(card.min + Vec2::new(8.0, 8.0), Vec2::new(live_width, 18.0)),
        live_text,
        true,
        style::LIVE_RED,
    );
    let location = format!("POV · Участок #{} · 1080p", object.id);
    let location_width = badge_width(ui, &location, style::mono_medium(10.0), false);
    render_badge(
        ui,
        Rect::from_min_size(
            egui::pos2(card.right() - 8.0 - location_width, card.top() + 8.0),
            Vec2::new(location_width, 18.0),
        ),
        &location,
        false,
        style::DARK_BADGE,
    );

    for index in 0..28 {
        let t = index as f32 / 27.0;
        let strip = Rect::from_min_max(
            egui::pos2(card.left(), card.bottom() - 28.0 + index as f32),
            egui::pos2(card.right(), card.bottom() - 28.0 + index as f32 + 1.0),
        );
        ui.painter().rect_filled(
            strip,
            0.0,
            Color32::from_rgba_unmultiplied(14, 14, 16, (224.0 * t) as u8),
        );
    }

    let controls = Rect::from_min_max(
        egui::pos2(card.left() + 10.0, card.bottom() - 30.0),
        egui::pos2(card.right() - 10.0, card.bottom() - 8.0),
    );
    let status_rect = Rect::from_min_size(controls.min, Vec2::new(controls.width() * 0.58, 22.0));
    text::paint_single_line(
        ui,
        status_rect,
        format!("Агент #{}", object.id),
        style::medium(11.0),
        style::AGENT_TEXT,
    );
    text::paint_single_line(
        ui,
        Rect::from_min_max(
            egui::pos2(controls.left() + controls.width() * 0.42, controls.top()),
            egui::pos2(controls.right() - 60.0, controls.bottom()),
        ),
        "01:24:08",
        style::mono_medium(10.5),
        style::TEXT_MUTED,
    );
    render_proof_control(
        ui,
        Rect::from_min_size(
            egui::pos2(controls.right() - 52.0, controls.top()),
            Vec2::splat(22.0),
        ),
        "volume-2",
        "Звук",
    );
    render_proof_control(
        ui,
        Rect::from_min_size(
            egui::pos2(controls.right() - 22.0, controls.top()),
            Vec2::splat(22.0),
        ),
        "maximize",
        "На весь экран",
    );

    let phase = (ui.input(|input| input.time) % 1.4) / 1.4;
    let pulse = if phase <= 0.5 {
        phase * 2.0
    } else {
        (1.0 - phase) * 2.0
    } as f32;
    let live_badge =
        Rect::from_min_size(card.min + Vec2::new(8.0, 8.0), Vec2::new(live_width, 18.0));
    ui.painter().circle_filled(
        egui::pos2(live_badge.left() + 7.0 + 2.5, live_badge.center().y),
        2.5 * (1.0 - 0.15 * pulse),
        Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * (1.0 - 0.6 * pulse)) as u8),
    );
    ui.ctx().request_repaint_after(Duration::from_millis(50));
    ui.painter().rect_stroke(
        card,
        CornerRadius::same(6),
        Stroke::new(1.0, style::BORDER),
        StrokeKind::Inside,
    );
}

fn badge_width(ui: &mut Ui, value: &str, font: FontId, dot: bool) -> f32 {
    let text_width = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(value.to_owned(), font, Color32::WHITE)
            .size()
            .x
    });
    text_width + 14.0 + if dot { 10.0 } else { 0.0 }
}

fn render_badge(ui: &mut Ui, rect: Rect, value: &str, dot: bool, fill: Color32) {
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
        StrokeKind::Inside,
    );
    let text_rect = Rect::from_min_max(
        rect.min + Vec2::new(7.0 + if dot { 10.0 } else { 0.0 }, 0.0),
        rect.max - Vec2::new(7.0, 0.0),
    );
    text::paint_single_line(
        ui,
        text_rect,
        value,
        style::mono_medium(10.0),
        style::AGENT_TEXT,
    );
}

fn render_proof_control(ui: &mut Ui, rect: Rect, icon: &str, tooltip: &str) {
    let response = ui.interact(rect, ui.scope_id().with(tooltip), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(255, 255, 255, 31),
        );
    }
    style::paint_icon(
        ui,
        Rect::from_center_size(rect.center(), Vec2::splat(13.0)),
        icon,
        style::AGENT_TEXT,
    );
    response.on_hover_text(tooltip);
}

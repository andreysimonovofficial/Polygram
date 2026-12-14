//! Диагностика и содержимое вкладки «Поли» внутри Sidebar.

use egui::{CornerRadius, Frame, Margin, RichText, Sense, Ui, Vec2};

use super::{VoiceMode, VoiceState};
use crate::app::sidebar::{style, text};

/// Непривязанная к `Child` проекция состояния для безопасной отрисовки панели.
pub(crate) struct VoicePanelData {
    pub active: bool,
    pub working: bool,
    pub status_title: String,
    pub level: f32,
    pub last_heard: String,
    pub response: String,
    pub error: String,
    pub hint: String,
}

impl VoiceState {
    pub(crate) fn panel_data(&self) -> VoicePanelData {
        VoicePanelData {
            active: self.active(),
            working: self.active()
                && matches!(self.status.state.as_str(), "executing" | "speaking"),
            status_title: self.status_title(),
            level: self.status.level,
            last_heard: self.status.last_heard.clone(),
            response: self.status.response.clone(),
            error: self.status.error.clone(),
            hint: match self.mode {
                VoiceMode::Local => "Скажите: «Поли, создай процесс Проверка голоса».".to_owned(),
                VoiceMode::GeminiLive => {
                    "Говорите естественно. Поли ответит голосом и сможет изменить карту.".to_owned()
                }
            },
        }
    }
}

pub(crate) fn render_panel(ui: &mut Ui, data: &VoicePanelData) {
    ui.spacing_mut().item_spacing.y = 10.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
        let color = if !data.error.is_empty() {
            egui::Color32::from_rgb(0xF8, 0x71, 0x71)
        } else if data.active {
            style::GREEN
        } else {
            style::TEXT_DIM
        };
        ui.painter().circle_filled(rect.center(), 3.5, color);
        ui.label(
            RichText::new(&data.status_title)
                .font(style::semibold(12.0))
                .color(style::TEXT),
        );
    });

    section_label(ui, "МИКРОФОН");
    ui.add(
        egui::ProgressBar::new(data.level.clamp(0.0, 1.0))
            .desired_height(6.0)
            .fill(if data.active {
                style::GREEN
            } else {
                style::TEXT_DIM
            }),
    );

    render_message_card(ui, "Слышу", &data.last_heard);
    render_message_card(ui, "Ответ Поли", &data.response);
    if !data.error.is_empty() {
        ui.add(
            egui::Label::new(
                RichText::new(&data.error)
                    .font(style::regular(12.0))
                    .line_height(Some(17.4))
                    .color(egui::Color32::from_rgb(0xF8, 0x71, 0x71)),
            )
            .wrap(),
        );
    }
    ui.add(
        egui::Label::new(
            RichText::new(&data.hint)
                .font(style::regular(11.0))
                .line_height(Some(16.0))
                .color(style::TEXT_DIM),
        )
        .wrap(),
    );
}

fn section_label(ui: &mut Ui, label: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
    text::paint_single_line(ui, rect, label, style::semibold(11.0), style::TEXT_DIM);
}

fn render_message_card(ui: &mut Ui, title: &str, value: &str) {
    Frame::new()
        .fill(style::AGENT_BUBBLE_BG)
        .stroke(egui::Stroke::new(1.0, style::CHIP_BORDER))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin {
            left: 11,
            top: 8,
            right: 11,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(
                RichText::new(title)
                    .font(style::medium(11.0))
                    .color(style::TEXT_DIM),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(if value.is_empty() { "—" } else { value })
                        .font(style::regular(12.5))
                        .line_height(Some(18.125))
                        .color(style::AGENT_TEXT),
                )
                .wrap(),
            );
        });
}

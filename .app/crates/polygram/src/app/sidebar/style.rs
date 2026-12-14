//! Визуальные токены Sidebar, перенесённые из утверждённого HTML-референса.

use egui::{Color32, FontFamily, FontId, Rect, Stroke, Ui};
use egui_lucide::Lucide;

pub const BG: Color32 = Color32::from_rgb(0x1A, 0x1A, 0x1A);
pub const INPUT_BG: Color32 = Color32::from_rgb(0x22, 0x22, 0x22);
pub const HOVER_BG: Color32 = Color32::from_rgb(0x25, 0x25, 0x25);
pub const STEP_HOVER_BG: Color32 = Color32::from_rgb(0x24, 0x24, 0x24);
pub const LOG_BG: Color32 = Color32::from_rgb(0x17, 0x17, 0x17);
pub const PROOF_BG: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
pub const EDIT_BG: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
pub const EDIT_BORDER: Color32 = Color32::from_rgb(0x3F, 0x3F, 0x46);
pub const AGENT_BUBBLE_BG: Color32 = Color32::from_rgb(0x20, 0x20, 0x22);
pub const PAUSE_BG: Color32 = Color32::from_rgb(0x26, 0x26, 0x27);
pub const PAUSE_HOVER_BG: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x30);
pub const BORDER: Color32 = Color32::from_rgb(0x37, 0x38, 0x39);
pub const SECTION_BORDER: Color32 = Color32::from_rgb(0x2A, 0x2B, 0x2D);
pub const CHIP_BORDER: Color32 = Color32::from_rgb(0x30, 0x31, 0x33);
pub const BORDER_HOVER: Color32 = Color32::from_rgb(0x4A, 0x4B, 0x4D);
pub const BORDER_FOCUS: Color32 = Color32::from_rgb(0x5A, 0x5B, 0x5E);
pub const TEXT: Color32 = Color32::WHITE;
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xD4, 0xD4, 0xD8);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xE4, 0xE4, 0xE7);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xAA);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x71, 0x71, 0x7A);
pub const AGENT_TEXT: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF5);
pub const GREEN: Color32 = Color32::from_rgb(0x4A, 0xDE, 0x80);
pub const LIVE_RED: Color32 = Color32::from_rgba_unmultiplied_const(0xDC, 0x26, 0x26, 224);
pub const DARK_BADGE: Color32 = Color32::from_rgba_unmultiplied_const(20, 20, 22, 204);

pub const TREE_WIDTH: f32 = 280.0;
pub const PROCESS_WIDTH: f32 = 400.0;
pub const ROW_HEIGHT: f32 = 30.0;

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("inter_medium".into()))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("inter_semibold".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("jetbrains_mono_regular".into()))
}

pub fn mono_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("jetbrains_mono_medium".into()))
}

pub fn icon(name: &str) -> Lucide {
    Lucide::from_name(name).unwrap_or(Lucide::FileCheck)
}

pub fn paint_icon(ui: &Ui, rect: Rect, name: &str, color: Color32) {
    crate::app::icons::paint_lucide_image(ui, rect, icon(name), color);
}

pub fn bottom_border(ui: &Ui, rect: Rect) {
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, SECTION_BORDER),
    );
}

pub fn right_border(ui: &Ui, rect: Rect) {
    ui.painter().line_segment(
        [rect.right_top(), rect.right_bottom()],
        Stroke::new(1.0, BORDER),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_lucide_icons_are_available() {
        for name in [
            "book-up",
            "building",
            "network",
            "bot",
            "brain",
            "circle-check",
            "chevron-down",
            "chevron-right",
            "settings",
            "pencil",
            "check",
            "volume-2",
            "maximize",
            "pause",
        ] {
            assert!(
                Lucide::from_name(name).is_some(),
                "missing Lucide icon: {name}"
            );
        }
    }
}

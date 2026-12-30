//! Мелкие части окна показателя: заголовок, подпись и ряд.

use egui::{Ui, Vec2};
use polygram_canvas::modal::MODAL_TEXT_MUTED;

use crate::app::sidebar::style;

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(title(text));
}

pub fn title(text: &str) -> egui::RichText {
    egui::RichText::new(text)
        .font(style::semibold(14.0))
        .color(MODAL_TEXT_MUTED)
}

pub fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.label(
        egui::RichText::new(text)
            .font(style::regular(12.0))
            .color(MODAL_TEXT_MUTED),
    );
}

/// Ряд, который переносится на новую строку.
pub fn row<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(8.0);
        ui.horizontal_wrapped(contents).inner
    })
    .inner
}

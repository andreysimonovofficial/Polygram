//! Мелкие части окна показателя: кнопка-выбор, крупное поле, подпись.

use egui::{vec2, Align2, Color32, CornerRadius, FontId, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_lucide::Lucide;
use polygram_canvas::modal::{
    MODAL_BORDER, MODAL_INPUT_BG, MODAL_INPUT_HOVER_BG, MODAL_INPUT_HOVER_BORDER, MODAL_TEXT, MODAL_TEXT_MUTED,
};
use polygram_canvas::paint_lucide;

use crate::app::sidebar::style;

const PICKED: Color32 = Color32::WHITE;
const PICKED_TEXT: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
const HEIGHT: f32 = 32.0;

/// Кнопка-выбор по ширине текста: выбранная белая.
pub fn chip(ui: &mut Ui, text: &str, picked: bool) -> bool {
    let width = ui.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_owned(), style::regular(13.0), MODAL_TEXT).size().x);
    choice(ui, text, picked, vec2(width + 20.0, HEIGHT), style::regular(13.0), None).clicked()
}

/// Кнопка-выбор заданного размера, при необходимости с иконкой слева.
pub fn choice(ui: &mut Ui, text: &str, picked: bool, size: Vec2, font: FontId, icon: Option<Lucide>) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered() || response.has_focus();
    let (fill, border, ink) = if picked {
        (PICKED, PICKED, PICKED_TEXT)
    } else if hovered {
        (MODAL_INPUT_HOVER_BG, MODAL_INPUT_HOVER_BORDER, MODAL_TEXT)
    } else {
        (MODAL_INPUT_BG, MODAL_BORDER, MODAL_TEXT)
    };
    ui.painter().rect(rect, CornerRadius::same(4), fill, Stroke::new(1.0, border), StrokeKind::Inside);
    match icon {
        Some(icon) => {
            let place = egui::Rect::from_center_size(rect.left_center() + vec2(17.0, 0.0), Vec2::splat(16.0));
            paint_lucide(ui, place, icon, ink);
            ui.painter().text(rect.left_center() + vec2(31.0, 0.0), Align2::LEFT_CENTER, text, font, ink);
        }
        None => {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, ink);
        }
    }
    let label = text.to_owned();
    response.widget_info(move || egui::WidgetInfo::selected(egui::WidgetType::Button, true, picked, &label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// День календаря: рамка появляется только под указателем.
pub fn day(ui: &mut Ui, text: &str, picked: bool, size: Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = if picked { PICKED } else if response.hovered() || response.has_focus() { MODAL_INPUT_HOVER_BORDER } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, style::regular(13.0), if picked { PICKED_TEXT } else { MODAL_TEXT });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Поле ввода во всю ширину.
pub fn field(ui: &mut Ui, text: &mut String, hint: &str, font: FontId) -> Response {
    let width = ui.available_width();
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(width)
            .margin(egui::Margin::symmetric(12, 9))
            .font(font)
            .text_color(MODAL_TEXT)
            .hint_text(hint),
    )
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text).font(style::semibold(13.0)).color(MODAL_TEXT_MUTED));
}

pub fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).font(style::regular(12.5)).color(MODAL_TEXT_MUTED));
}

/// Ряд, который переносится на новую строку.
pub fn row<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        ui.horizontal_wrapped(contents).inner
    })
    .inner
}

//! Типографика Sidebar: многоточие и выравнивание однострочного текста.

use egui::{Align, Align2, Color32, FontId, Rect, Ui, Vec2};

/// Укоротить текст с многоточием по фактической ширине выбранного шрифта.
pub fn ellipsize(ui: &mut Ui, text: &str, max_width: f32, font: &FontId) -> String {
    ui.fonts_mut(|fonts| {
        let mut measure = |value: &str| {
            fonts
                .layout_no_wrap(value.to_owned(), font.clone(), Color32::WHITE)
                .size()
                .x
        };
        crate::app::sidebar::text::ellipsize_by(text, max_width, &mut measure)
    })
}

fn ellipsize_by(text: &str, max_width: f32, measure: &mut impl FnMut(&str) -> f32) -> String {
    const ELLIPSIS: char = '…';
    if max_width <= 0.0 {
        return String::new();
    }
    if measure(text) <= max_width {
        return text.to_owned();
    }
    if measure(&ELLIPSIS.to_string()) > max_width {
        return String::new();
    }

    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high + 1) / 2;
        let mut candidate: String = chars[..mid].iter().copied().collect();
        candidate.push(ELLIPSIS);
        if measure(&candidate) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut shortened: String = chars[..low].iter().copied().collect();
    shortened.push(ELLIPSIS);
    shortened
}

/// Нарисовать однострочный текст по вертикальному центру заданного прямоугольника.
pub fn paint_single_line(
    ui: &mut Ui,
    rect: Rect,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
) {
    let text = ellipsize(ui, &text.into(), rect.width(), &font);
    let galley = ui.fonts_mut(|fonts| fonts.layout_no_wrap(text, font, color));
    let position = rect.left_center() + Vec2::new(0.0, -galley.size().y * 0.5);
    ui.painter().galley(position, galley, color);
}

/// Нарисовать однострочный текст с выравниванием по правому краю.
pub fn paint_single_line_right(
    ui: &mut Ui,
    rect: Rect,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
) {
    let text = ellipsize(ui, &text.into(), rect.width(), &font);
    let galley = ui.fonts_mut(|fonts| fonts.layout_no_wrap(text, font, color));
    let position = rect.right_center() + Vec2::new(-galley.size().x, -galley.size().y * 0.5);
    ui.painter().galley(position, galley, color);
}

/// Нарисовать текст внутри прямоугольника с заданным выравниванием.
#[allow(dead_code)]
pub fn paint_aligned(
    ui: &mut Ui,
    rect: Rect,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    align: Align,
) {
    let text = ellipsize(ui, &text.into(), rect.width(), &font);
    let anchor = match align {
        Align::LEFT => Align2::LEFT_CENTER,
        Align::Center => Align2::CENTER_CENTER,
        Align::RIGHT => Align2::RIGHT_CENTER,
    };
    let position = match align {
        Align::LEFT => rect.left_center(),
        Align::Center => rect.center(),
        Align::RIGHT => rect.right_center(),
    };
    ui.painter().text(position, anchor, text, font, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsize_preserves_unicode_and_fits_width() {
        let mut measure = |value: &str| value.chars().count() as f32;
        assert_eq!(ellipsize_by("Привет", 100.0, &mut measure), "Привет");
        assert_eq!(ellipsize_by("Привет", 4.0, &mut measure), "При…");
        assert_eq!(ellipsize_by("Привет", 0.5, &mut measure), "");
    }
}

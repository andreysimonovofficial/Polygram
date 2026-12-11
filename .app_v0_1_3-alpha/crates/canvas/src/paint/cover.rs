//! Компактная обложка процесса и общее укорачивание текста.

use egui::{Color32, Painter, Rect, Stroke, StrokeKind, Vec2};
use polygram_core::{DynamicState, ObjectGeom};

use crate::paint::constants::OBJECT_ACCENT_WIDTH_PX;
use crate::paint::process_header::paint_process_header;
use crate::paint::status::StatusFlags;
use crate::paint::style;

/// Ограничить содержимое шириной карточки и родительского отдела.
fn cover_content_max_width(card_width: f32, parent_card_width: Option<f32>) -> f32 {
    card_width
        .min(parent_card_width.unwrap_or(card_width))
        .max(0.0)
}

/// Укоротить текст с многоточием по фактически измеренной ширине.
pub(crate) fn ellipsize_to_width(
    text: &str,
    max_width: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> String {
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

/// Нарисовать компактную обложку в новой шапочной компоновке.
#[allow(clippy::too_many_arguments)]
pub fn paint_process_cover(
    painter: &Painter,
    ui: &egui::Ui,
    object: &ObjectGeom,
    card_rect: Rect,
    parent_card_width: Option<f32>,
    process_radius: f32,
    zoom: f32,
    _theme: &crate::Theme,
    is_selected: bool,
    dynamic: &DynamicState,
) -> bool {
    let flags = StatusFlags::from_object(object, dynamic);
    style::paint_card_background(painter, card_rect, process_radius, style::PROCESS_BG, flags);

    let content_width = cover_content_max_width(card_rect.width(), parent_card_width);
    if content_width > 0.0 {
        let content_rect =
            Rect::from_min_size(card_rect.min, Vec2::new(content_width, card_rect.height()));
        paint_process_header(
            painter,
            ui,
            object,
            content_rect,
            process_radius,
            true,
            flags,
            zoom,
        );
    }
    style::paint_left_accent(
        painter,
        card_rect,
        process_radius,
        OBJECT_ACCENT_WIDTH_PX * zoom,
        flags,
        is_selected,
    );

    if is_selected {
        painter.rect_stroke(
            card_rect,
            process_radius,
            Stroke::new(zoom, Color32::WHITE),
            StrokeKind::Inside,
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{cover_content_max_width, ellipsize_to_width};

    fn char_width(text: &str) -> f32 {
        text.chars().count() as f32
    }

    #[test]
    fn cover_width_uses_card_and_parent_limits() {
        assert_eq!(cover_content_max_width(512.0, None), 512.0);
        assert_eq!(cover_content_max_width(512.0, Some(480.0)), 480.0);
        assert_eq!(cover_content_max_width(320.0, Some(480.0)), 320.0);
        assert_eq!(cover_content_max_width(512.0, Some(-1.0)), 0.0);
    }

    #[test]
    fn text_is_shortened_to_the_available_width() {
        assert_eq!(ellipsize_to_width("abc", 3.0, char_width), "abc");
        assert_eq!(ellipsize_to_width("abcdef", 4.0, char_width), "abc…");
        assert_eq!(ellipsize_to_width("abcdef", 0.5, char_width), "");
    }

    #[test]
    fn text_shortening_preserves_utf8_boundaries() {
        assert_eq!(ellipsize_to_width("Привет", 4.0, char_width), "При…");
    }
}

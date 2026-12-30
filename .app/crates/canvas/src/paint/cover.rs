//! Компактная обложка процесса и общее укорачивание текста.

use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use polygram_core::{DynamicState, ObjectGeom};

use crate::icons::{default_icon_for, paint_lucide};
use crate::paint::constants::OBJECT_ACCENT_WIDTH_PX;
use crate::paint::status::StatusFlags;
use crate::paint::style::{self, ID_TEXT, TEXT};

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

fn wrap_title_to_lines(
    text: &str,
    max_width: f32,
    max_lines: usize,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<String> {
    if text.is_empty() || max_width <= 0.0 || max_lines == 0 {
        return Vec::new();
    }

    let words: Vec<&str> = text.split_whitespace().collect();
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in words {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if measure(&candidate) <= max_width {
            current = candidate;
        } else {
            if !current.is_empty() {
                lines.push(current.clone());
                if lines.len() == max_lines {
                    break;
                }
                current = String::new();
            }
            let pieces = ellipsize_word_to_width(word, max_width, &mut measure);
            if pieces.len() == 1 {
                current = pieces[0].clone();
            } else {
                lines.extend(pieces);
                break;
            }
        }
    }
    if lines.len() < max_lines && !current.is_empty() {
        lines.push(current);
    }

    let consumed: usize = lines.iter().map(|line| line.chars().count()).sum();
    if consumed < text.chars().count() {
        if let Some(last) = lines.last_mut() {
            *last = ellipsize_to_width(last, max_width, &mut measure);
        } else {
            lines.push(ellipsize_to_width(text, max_width, &mut measure));
        }
    }
    lines
}

fn ellipsize_word_to_width(
    word: &str,
    max_width: f32,
    measure: &mut impl FnMut(&str) -> f32,
) -> Vec<String> {
    if measure(word) <= max_width {
        return vec![word.to_owned()];
    }
    vec![ellipsize_to_width(word, max_width, measure)]
}

fn paint_centered_cover(
    painter: &Painter,
    ui: &egui::Ui,
    object: &ObjectGeom,
    rect: Rect,
    flags: StatusFlags,
    zoom: f32,
) {
    let icon = default_icon_for(object.kind, &object.icon);
    let icon_box_size = 92.0 * zoom;
    let icon_size = 52.0 * zoom;
    let title_font = FontId::new(26.0 * zoom, FontFamily::Name("inter_semibold".into()));
    let id_font = FontId::new(
        12.0 * zoom,
        FontFamily::Name("jetbrains_mono_regular".into()),
    );
    let id_text = format!("#{}", object.id);

    painter.text(
        Pos2::new(rect.max.x - 16.0 * zoom, rect.min.y + 14.0 * zoom),
        Align2::RIGHT_TOP,
        id_text,
        id_font,
        ID_TEXT,
    );

    let title_width = rect.width() * 0.86;
    let title_font_height = 26.0 * zoom * 1.15;
    let title_lines = wrap_title_to_lines(&object.name, title_width, 3, |text| {
        painter
            .layout_no_wrap(text.to_owned(), title_font.clone(), TEXT)
            .size()
            .x
    });
    let title_height = title_lines.len() as f32 * title_font_height;
    let gap = 12.0 * zoom;
    let block_height = icon_box_size + gap + title_height;
    let block_top = rect.center().y - block_height / 2.0;

    let icon_box = Rect::from_center_size(
        Pos2::new(rect.center().x, block_top + icon_box_size / 2.0),
        Vec2::splat(icon_box_size),
    );
    painter.rect_filled(
        icon_box,
        12.0 * zoom,
        if flags.waiting {
            Color32::from_rgba_unmultiplied(248, 113, 113, 25)
        } else if flags.surplus {
            Color32::from_rgba_unmultiplied(251, 191, 36, 25)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 15)
        },
    );
    painter.rect_stroke(
        icon_box,
        12.0 * zoom,
        Stroke::new(
            zoom,
            if flags.waiting {
                Color32::from_rgba_unmultiplied(248, 113, 113, 61)
            } else if flags.surplus {
                Color32::from_rgba_unmultiplied(251, 191, 36, 61)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 25)
            },
        ),
        StrokeKind::Inside,
    );
    paint_lucide(
        ui,
        Rect::from_center_size(icon_box.center(), Vec2::splat(icon_size)),
        icon,
        style::status_color(flags),
    );

    let title_top = icon_box.max.y + gap;
    for (index, line) in title_lines.iter().enumerate() {
        painter.text(
            Pos2::new(
                rect.center().x,
                title_top + title_font_height * (index as f32 + 0.5),
            ),
            Align2::CENTER_CENTER,
            line,
            title_font.clone(),
            TEXT,
        );
    }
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
        paint_centered_cover(painter, ui, object, content_rect, flags, zoom);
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

//! Рисование обложки процесса (когда не наведено).

use egui::{Align2, Color32, FontId, FontFamily, Painter, Pos2, Rect, Vec2};
use polygram_core::ObjectGeom;
use polygram_core::types::StatusCode;
use polygram_core::DynamicState;
use crate::icons::{default_icon_for, paint_lucide};
use crate::paint::constants::COVER_CONTENT_SCALE;

/// Вычислить предел ширины содержимого обложки по карточке и родительскому отделу.
fn cover_content_max_width(card_width: f32, parent_card_width: Option<f32>) -> f32 {
    card_width
        .min(parent_card_width.unwrap_or(card_width))
        .max(0.0)
}

/// Укоротить текст с многоточием так, чтобы его измеренная ширина не превышала предел.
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

/// Нарисовать обложку процесса (фон + иконка + название + плашка #ID + строка со статусом).
/// Возвращает `true`, если обложка была нарисована (т.е. процесс не наведён).
pub fn paint_process_cover(
    painter: &Painter,
    ui: &egui::Ui,
    object: &ObjectGeom,
    card_rect: Rect,
    parent_card_width: Option<f32>,
    process_radius: f32,
    zoom: f32,
    theme: &crate::Theme,
    is_selected: bool,
    dynamic: &DynamicState,
) -> bool {
    let is_hovered = false; // cover is only painted when not hovered
    let _ = is_hovered;

    // Фон полностью перекрывает площадь процесса.
    painter.rect_filled(card_rect, process_radius, Color32::from_rgb(32, 32, 32));

    // Контур обложки — белый при выделении, иначе #373839.
    let border_width = 1.0 * zoom;
    let border_color = if is_selected {
        Color32::WHITE
    } else {
        Color32::from_rgb(55, 56, 57)
    };
    painter.rect_stroke(
        card_rect,
        process_radius,
        egui::Stroke::new(border_width, border_color),
        egui::StrokeKind::Middle,
    );

    // Иконка обложки: 10 клеток / 3, строго по центру, белый цвет.
    // Содержимое обложки увеличено в 2 раза, чтобы быть соразмерным площади карточки.
    // Ширина ограничена собственной карточкой и экранной шириной родительского отдела.
    let max_cover_width = cover_content_max_width(card_rect.width(), parent_card_width);
    let cover_icon_side = (10.0 / 3.0) * (theme.cell_size * zoom) * COVER_CONTENT_SCALE;
    let cover_icon_side = cover_icon_side.min(max_cover_width);
    let cover_icon = default_icon_for(object.kind, &object.icon);
    let center = card_rect.center();

    // Имя объекта и #ID — в вертикальный стек с иконкой, весь стек
    // центрируется относительно центра обложки.
    let name_sig = format!("{}", object.name);
    let id_sig = format!("#{}", object.id);
    let name_size = 13.0 * zoom * COVER_CONTENT_SCALE;
    let name_size = name_size.min(max_cover_width);
    let id_size = 11.0 * zoom * COVER_CONTENT_SCALE;
    let id_size = id_size.min(max_cover_width);
    let name_color = Color32::WHITE;
    let id_color = Color32::from_rgb(0xA1, 0xA1, 0xAA);
    let gap = 8.0 * zoom * COVER_CONTENT_SCALE;

    let name_font = FontId::new(name_size, FontFamily::Name("inter_semibold".into()));
    let id_font = FontId::new(id_size, FontFamily::Name("inter_medium".into()));
    let name_sig = ellipsize_to_width(&name_sig, max_cover_width, |text| {
        painter
            .layout_no_wrap(text.to_owned(), name_font.clone(), name_color)
            .size()
            .x
    });
    let pill_h = id_size * 1.4;
    let pill_padding = 8.0 * zoom * COVER_CONTENT_SCALE;
    let pill_w = id_sig.len() as f32 * id_size * 0.52 + pill_padding;
    let pill_w = pill_w.max(id_size * 2.0);
    let pill_w = pill_w.min(max_cover_width);
    let id_sig = ellipsize_to_width(&id_sig, (pill_w - pill_padding).max(0.0), |text| {
        painter
            .layout_no_wrap(text.to_owned(), id_font.clone(), id_color)
            .size()
            .x
    });

    // Статус процесса: ожидание и избыток вычисляются независимо,
    // чтобы оба индикатора горели одновременно при наличии обоих статусов.
    let has_expected = object
        .requests
        .iter()
        .chain(object.results.iter())
        .any(|e| dynamic.status[e.ix as usize] == StatusCode::Expected);
    let has_surplus = object
        .requests
        .iter()
        .chain(object.results.iter())
        .any(|e| dynamic.status[e.ix as usize] == StatusCode::Surplus);
    let waiting_color = if has_expected { theme.status_deficit } else { Color32::from_rgb(77, 77, 77) };
    let surplus_color = if has_surplus { theme.status_warning } else { Color32::from_rgb(77, 77, 77) };

    // Высота строки со статусом равна высоте плашки #ID.
    let status_h = pill_h;
    let status_gap = gap;

    let stack_h = cover_icon_side + gap + name_size + gap + pill_h + status_gap + status_h;
    let start_y = center.y - stack_h / 2.0;

    // Иконка — сверху стека, по горизонтали по центру обложки.
    let icon_rect = Rect::from_center_size(
        Pos2::new(center.x, start_y + cover_icon_side / 2.0),
        Vec2::splat(cover_icon_side),
    );
    paint_lucide(ui, icon_rect, cover_icon, Color32::WHITE);

    // Название объекта — по центру стека, по горизонтали по центру обложки.
    let name_y = start_y + cover_icon_side + gap + name_size / 2.0;
    painter.text(
        Pos2::new(center.x, name_y),
        Align2::CENTER_CENTER,
        &name_sig,
        name_font,
        name_color,
    );

    // Плашка #ID — снизу стека, по горизонтали по центру обложки.
    let pill_y = start_y + cover_icon_side + gap + name_size + gap + pill_h / 2.0;
    let pill_rect = Rect::from_center_size(
        Pos2::new(center.x, pill_y),
        Vec2::new(pill_w, pill_h),
    );
    let pill_radius = 2.0 * zoom * COVER_CONTENT_SCALE;
    let pill_border = egui::Stroke::new(1.0 * zoom * COVER_CONTENT_SCALE, Color32::from_rgb(0x37, 0x38, 0x39));
    painter.rect_filled(
        pill_rect,
        pill_radius,
        Color32::from_rgb(0x25, 0x25, 0x25),
    );
    painter.rect_stroke(
        pill_rect,
        pill_radius,
        pill_border,
        egui::StrokeKind::Middle,
    );
    painter.text(
        pill_rect.center(),
        Align2::CENTER_CENTER,
        &id_sig,
        id_font,
        id_color,
    );

    // Строка со статусом: две иконки (Ожидание, Избыток) под плашкой #ID.
    let status_y = pill_y + pill_h / 2.0 + status_gap + status_h / 2.0;
    let status_content_w = 2.0 * status_h + status_gap;
    let status_scale = if status_content_w > max_cover_width && status_content_w > 0.0 {
        max_cover_width / status_content_w
    } else {
        1.0
    };
    let status_icon_size = status_h * status_scale;
    let status_icon_gap = status_gap * status_scale;
    let total_w = 2.0 * status_icon_size + status_icon_gap;
    let left_x = center.x - total_w / 2.0;
    let waiting_cx = left_x + status_icon_size / 2.0;
    let surplus_cx = left_x + status_icon_size + status_icon_gap + status_icon_size / 2.0;
    paint_lucide(
        ui,
        Rect::from_center_size(Pos2::new(waiting_cx, status_y), Vec2::splat(status_icon_size)),
        egui_lucide::Lucide::Clock,
        waiting_color,
    );
    paint_lucide(
        ui,
        Rect::from_center_size(Pos2::new(surplus_cx, status_y), Vec2::splat(status_icon_size)),
        egui_lucide::Lucide::SquareExclamationPoint,
        surplus_color,
    );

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

//! Рисование шапки процесса: иконка, название, #ID, иконки статуса.

use egui::{Align2, Color32, FontId, FontFamily, Painter, Pos2, Rect, Vec2};
use polygram_core::ObjectGeom;
use polygram_core::types::{NodeKind, StatusCode};
use polygram_core::DynamicState;
use crate::icons::{default_icon_for, paint_lucide};
use egui_lucide::Lucide;
use crate::theme::Theme;

/// Рисовать шапку процесса: иконку типа, название, #ID, иконки ожидания/избытка.
/// Возвращает вычисленный цвет статуса процесса.
pub fn paint_process_header(
    painter: &Painter,
    ui: &egui::Ui,
    object: &ObjectGeom,
    dynamic: &DynamicState,
    theme: &Theme,
    ox: f32,
    oy: f32,
    header_h: f32,
    card_w: f32,
    zoom: f32,
    padding: f32,
    icon_size: f32,
    gap: f32,
) -> StatusCode {
    let header_cy = oy + header_h / 2.0;

    // Ожидание и избыток вычисляются независимо, чтобы оба индикатора горели одновременно.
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
    let process_status = if has_expected {
        StatusCode::Expected
    } else if has_surplus {
        StatusCode::Surplus
    } else {
        StatusCode::Ok
    };
    let process_type_color = if has_expected {
        theme.status_deficit
    } else if has_surplus {
        theme.status_warning
    } else {
        theme.text_muted
    };
    let process_waiting_color = if has_expected {
        theme.status_deficit
    } else {
        Color32::from_rgb(77, 77, 77)
    };
    let process_surplus_color = if has_surplus {
        theme.status_warning
    } else {
        Color32::from_rgb(77, 77, 77)
    };

    // Иконка типа процесса (book-up-2).
    paint_lucide(
        ui,
        Rect::from_center_size(
            Pos2::new(ox + padding + icon_size / 2.0, header_cy),
            Vec2::splat(icon_size),
        ),
        default_icon_for(NodeKind::Process, &object.icon),
        process_type_color,
    );

    // Название процесса укорачивается до фактически свободного места перед ID.
    let title_x = ox + padding + icon_size + 8.0 * zoom;
    let id_right = ox + card_w - padding - 2.0 * icon_size - 2.0 * gap;
    let id_text = format!("#{}", object.id);
    let title_font = FontId::new(20.0 * zoom, FontFamily::Proportional);
    let id_font = FontId::new(20.0 * zoom, FontFamily::Proportional);
    let id_width = painter
        .layout_no_wrap(id_text.clone(), id_font.clone(), theme.text_muted)
        .size()
        .x;
    let title = header_title(
        painter,
        &object.name,
        title_font.clone(),
        title_x,
        id_right,
        id_width,
        zoom,
    );
    painter.text(
        Pos2::new(title_x, header_cy),
        Align2::LEFT_CENTER,
        &title,
        title_font,
        theme.text,
    );

    // #ID процесса (справа, до иконок статуса).
    painter.text(
        Pos2::new(id_right, header_cy),
        Align2::RIGHT_CENTER,
        &id_text,
        id_font,
        theme.text_muted,
    );

    // Иконка Ожидание (clock-exclamation-point) — перед иконкой избытка.
    let surplus_cx = ox + card_w - padding - icon_size / 2.0;
    let waiting_cx = surplus_cx - icon_size - gap;
    paint_lucide(
        ui,
        Rect::from_center_size(Pos2::new(waiting_cx, header_cy), Vec2::splat(icon_size)),
        Lucide::Clock,
        process_waiting_color,
    );

    // Иконка Избыток (square-exclamation-point) — крайнюю справа.
    paint_lucide(
        ui,
        Rect::from_center_size(Pos2::new(surplus_cx, header_cy), Vec2::splat(icon_size)),
        Lucide::SquareExclamationPoint,
        process_surplus_color,
    );

    process_status
}

/// Укоротить название шапки до свободного места между иконкой типа и ID.
fn header_title(
    painter: &Painter,
    name: &str,
    font: FontId,
    title_x: f32,
    id_right: f32,
    id_width: f32,
    zoom: f32,
) -> String {
    let available = (id_right - id_width - 8.0 * zoom - title_x).max(0.0);
    super::cover::ellipsize_to_width(name, available, |text| {
        painter
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hovered_header_ellipsizes_long_name_before_id() {
        let context = egui::Context::default();
        let mut title = String::new();
        let mut available = 0.0;
        let mut output = context.run_ui(egui::RawInput::default(), |ctx| {
            let painter = ctx.debug_painter();
            available = 72.0;
            title = header_title(
                &painter,
                "Очень длинное название Процесса, которое не должно перекрывать ID",
                FontId::new(20.0, FontFamily::Proportional),
                0.0,
                100.0,
                20.0,
                1.0,
            );
        });
        output.textures_delta.clear();
        assert!(title.ends_with('…'), "title must be shortened: {title}");
        assert!(title.len() < 72);
        assert!(available > 0.0);
    }
}

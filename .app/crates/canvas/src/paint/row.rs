//! Строка показателя: статусная полоса, точка, имя, плашка и значение.

use egui::{Align2, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use polygram_core::types::{Direction, StatusCode};
use polygram_core::{DynamicState, EntryGeom, MetricValue};

use crate::paint::constants::{
    METRIC_TEXT_FONT_SIZE_PX, ROW_ACCENT_WIDTH_PX, ROW_BORDER_RADIUS_PX, ROW_PADDING_X_PX,
    STATUS_DOT_SIZE_PX,
};
use crate::paint::cover::ellipsize_to_width;
use crate::paint::style::{self, ID_TEXT, NEUTRAL, ROW_TEXT, TEXT};

/// Значение показателя с сохранением исходного типа и дробной части.
pub fn metric_value_text(entry: &EntryGeom, dynamic: &DynamicState, _dir: Direction) -> String {
    let unit = if entry.unit.is_empty() {
        String::new()
    } else {
        format!(" {}", entry.unit)
    };
    let required = dynamic
        .required
        .get(entry.ix as usize)
        .cloned()
        .unwrap_or(MetricValue::Null);
    // И Запрос, и Результат показывают единый формат «Факт / План».
    format!("{} / {}{}", entry.value, required, unit)
}

/// Нарисовать строку показателя по CSS-референсу.
pub fn paint_metric_row(
    painter: &Painter,
    rect: Rect,
    entry: &EntryGeom,
    dynamic: &DynamicState,
    zoom: f32,
    is_highlighted: bool,
    dir: Direction,
) {
    let status = dynamic
        .status
        .get(entry.ix as usize)
        .copied()
        .unwrap_or(StatusCode::Ok);
    let (background, accent, tag) = style::row_status_colors(status);
    let radius = ROW_BORDER_RADIUS_PX * zoom;
    painter.rect_filled(rect, radius, background);
    style::paint_row_accent(
        painter,
        rect,
        radius,
        ROW_ACCENT_WIDTH_PX * zoom,
        accent,
        is_highlighted,
    );
    if is_highlighted {
        painter.rect_stroke(rect, radius, Stroke::new(zoom, TEXT), StrokeKind::Inside);
    }

    let padding = ROW_PADDING_X_PX * zoom;
    let dot_size = STATUS_DOT_SIZE_PX * zoom;
    let center_y = rect.center().y;
    let dot_rect = Rect::from_center_size(
        Pos2::new(rect.min.x + padding + dot_size / 2.0, center_y),
        Vec2::splat(dot_size),
    );
    painter.circle_filled(dot_rect.center(), dot_size / 2.0, accent);

    let value_font = FontId::new(
        METRIC_TEXT_FONT_SIZE_PX * zoom,
        FontFamily::Name("jetbrains_mono_medium".into()),
    );
    let value_text = metric_value_text(entry, dynamic, dir);
    // Внешний источник молчит: значение серое, чтобы его не приняли за сегодняшнее.
    let value_color = if dynamic.stale.get(entry.ix as usize) == Some(&true) {
        NEUTRAL
    } else {
        TEXT
    };
    let value_width = painter
        .layout_no_wrap(value_text.clone(), value_font.clone(), TEXT)
        .size()
        .x;
    let value_right = rect.max.x - padding;
    let value_left = value_right - value_width;
    painter.text(
        Pos2::new(value_right, center_y),
        Align2::RIGHT_CENTER,
        value_text,
        value_font,
        value_color,
    );

    let mut right_limit = value_left;
    if let Some((label, tag_bg, tag_text)) = tag {
        let tag_font = FontId::new(11.0 * zoom, FontFamily::Name("inter_medium".into()));
        let tag_width = painter
            .layout_no_wrap(label.to_owned(), tag_font.clone(), tag_text)
            .size()
            .x
            + 14.0 * zoom;
        let tag_height = 17.2 * zoom;
        let tag_right = value_left - 8.0 * zoom;
        let tag_rect = Rect::from_center_size(
            Pos2::new(tag_right - tag_width / 2.0, center_y),
            Vec2::new(tag_width, tag_height),
        );
        painter.rect_filled(tag_rect, tag_height / 2.0, tag_bg);
        painter.text(
            tag_rect.center(),
            Align2::CENTER_CENTER,
            label,
            tag_font,
            tag_text,
        );
        right_limit = tag_rect.min.x;
    }

    let name_x = rect.min.x + padding + dot_size + 8.0 * zoom;
    let name_font = FontId::new(METRIC_TEXT_FONT_SIZE_PX * zoom, FontFamily::Proportional);
    let name = ellipsize_to_width(
        &entry.title,
        (right_limit - 8.0 * zoom - name_x).max(0.0),
        |text| {
            painter
                .layout_no_wrap(text.to_owned(), name_font.clone(), ROW_TEXT)
                .size()
                .x
        },
    );
    painter.text(
        Pos2::new(name_x, center_y),
        Align2::LEFT_CENTER,
        name,
        name_font,
        ROW_TEXT,
    );
}

/// Нарисовать строку добавления в нейтральном стиле показателя.
pub fn paint_add_row(
    painter: &Painter,
    rect: Rect,
    zoom: f32,
    _theme: &crate::Theme,
    is_hovered: bool,
) {
    let radius = ROW_BORDER_RADIUS_PX * zoom;
    painter.rect_filled(rect, radius, style::ROW_BG);
    painter.rect_filled(
        Rect::from_min_size(
            rect.min,
            Vec2::new(ROW_ACCENT_WIDTH_PX * zoom, rect.height()),
        ),
        0.0,
        NEUTRAL,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "+ Добавить показатель",
        FontId::new(METRIC_TEXT_FONT_SIZE_PX * zoom, FontFamily::Proportional),
        if is_hovered { ROW_TEXT } else { ID_TEXT },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_keep_decimal_precision_and_units() {
        let entry = EntryGeom {
            ix: 0,
            name: "rate".into(),
            title: "Курс".into(),
            value: MetricValue::Number(12.5),
            supplied: MetricValue::Null,
            unit: "шт".into(),
            description: String::new(),
        };
        let dynamic = DynamicState {
            required: vec![MetricValue::Number(20.25)],
            ..Default::default()
        };
        assert_eq!(
            metric_value_text(&entry, &dynamic, Direction::Request),
            "12,5 / 20,25 шт"
        );
        assert_eq!(
            metric_value_text(&entry, &dynamic, Direction::Result),
            "12,5 / 20,25 шт"
        );
    }
}

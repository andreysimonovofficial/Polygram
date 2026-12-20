//! Шапка процесса: фоновый силуэт, inline-иконка, название и #ID.

use egui::{Align2, FontFamily, FontId, Painter, Pos2, Rect, Vec2};
use polygram_core::{types::NodeKind, ObjectGeom};

use crate::icons::{default_icon_for, paint_lucide, paint_lucide_rotated};
use crate::paint::constants::{
    ICON_SIZE_PX, PROCESS_BODY_LEFT_PX, PROCESS_BODY_RIGHT_PX, PROCESS_TITLE_FONT_SIZE_PX,
};
use crate::paint::cover::ellipsize_to_width;
use crate::paint::status::StatusFlags;
use crate::paint::style::{self, ID_TEXT, TEXT};

/// Нарисовать шапку процесса по варианту «Фоновый силуэт».
pub fn paint_process_header(
    painter: &Painter,
    ui: &egui::Ui,
    object: &ObjectGeom,
    rect: Rect,
    radius: f32,
    round_bottom: bool,
    flags: StatusFlags,
    zoom: f32,
) {
    style::paint_header_background(painter, rect, radius, round_bottom, flags);

    let icon = default_icon_for(NodeKind::Process, &object.icon);
    let watermark_size = 54.0 * zoom;
    let watermark_right = 44.0 * zoom;
    let watermark_rect = Rect::from_center_size(
        Pos2::new(
            rect.max.x - watermark_right - watermark_size / 2.0,
            rect.center().y,
        ),
        Vec2::splat(watermark_size),
    );
    let (watermark_color, watermark_alpha) = style::watermark_style(flags, false);
    paint_lucide_rotated(
        ui,
        watermark_rect,
        icon,
        watermark_color,
        watermark_alpha,
        -10.0,
    );

    let icon_size = ICON_SIZE_PX * zoom;
    let left = PROCESS_BODY_LEFT_PX * zoom;
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.min.x + left + icon_size / 2.0, rect.center().y),
        Vec2::splat(icon_size),
    );
    paint_lucide(ui, icon_rect, icon, style::status_color(flags));

    let title_x = icon_rect.max.x + 8.0 * zoom;
    let id_right = rect.max.x - PROCESS_BODY_RIGHT_PX * zoom;
    let id_text = format!("#{}", object.id);
    let id_font = FontId::new(
        11.0 * zoom,
        FontFamily::Name("jetbrains_mono_regular".into()),
    );
    let id_width = painter
        .layout_no_wrap(id_text.clone(), id_font.clone(), ID_TEXT)
        .size()
        .x;
    let title_font = FontId::new(
        PROCESS_TITLE_FONT_SIZE_PX * zoom,
        FontFamily::Name("inter_semibold".into()),
    );
    let available = (id_right - id_width - 10.0 * zoom - title_x).max(0.0);
    let title = ellipsize_to_width(&object.name, available, |text| {
        painter
            .layout_no_wrap(text.to_owned(), title_font.clone(), TEXT)
            .size()
            .x
    });
    painter.text(
        Pos2::new(title_x, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        title_font,
        TEXT,
    );
    painter.text(
        Pos2::new(id_right, rect.center().y),
        Align2::RIGHT_CENTER,
        id_text,
        id_font,
        ID_TEXT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_ellipsizes_long_name_before_id() {
        let context = egui::Context::default();
        let mut title = String::new();
        let mut output = context.run_ui(egui::RawInput::default(), |ctx| {
            let painter = ctx.debug_painter();
            let font = FontId::new(15.0, FontFamily::Name("inter_semibold".into()));
            title = ellipsize_to_width(
                "Очень длинное название Процесса, которое не должно перекрывать ID",
                72.0,
                |text| {
                    painter
                        .layout_no_wrap(text.to_owned(), font.clone(), TEXT)
                        .size()
                        .x
                },
            );
        });
        output.textures_delta.clear();
        assert!(title.ends_with('…'), "title must be shortened: {title}");
    }
}

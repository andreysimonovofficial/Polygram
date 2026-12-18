//! Рамка и компактная обложка отдела по CSS-референсу «Фоновый силуэт».

use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use polygram_core::{DynamicState, ObjectGeom};

use crate::icons::{default_icon_for, paint_lucide, paint_lucide_rotated};
use crate::paint::constants::{
    DEPARTMENT_BORDER_RADIUS_PX, DEPARTMENT_HEADER_H_PX, DEPARTMENT_ICON_SIZE_PX,
    DEPARTMENT_LEFT_PX, DEPARTMENT_RIGHT_PX, OBJECT_ACCENT_WIDTH_PX,
};
use crate::paint::cover::ellipsize_to_width;
use crate::paint::status::StatusFlags;
use crate::paint::style::{self, BORDER, ID_TEXT, TEXT};
use crate::theme::Theme;

/// Нарисовать раскрытую рамку или фиксированную обложку отдела.
#[allow(clippy::too_many_arguments)]
pub fn paint_department_frame(
    painter: &Painter,
    ui: &egui::Ui,
    object: &ObjectGeom,
    objects: &[ObjectGeom],
    rect_px: Rect,
    zoom: f32,
    _theme: &Theme,
    is_revealed: bool,
    is_selected: bool,
    process_count: usize,
    dynamic: &DynamicState,
) {
    let flags = StatusFlags::from_department(objects, dynamic, object);
    let radius = DEPARTMENT_BORDER_RADIUS_PX * zoom;
    style::paint_card_background(painter, rect_px, radius, style::DEPARTMENT_BG, flags);

    let header_rect = if is_revealed {
        Rect::from_min_size(
            rect_px.min,
            Vec2::new(rect_px.width(), DEPARTMENT_HEADER_H_PX * zoom),
        )
    } else {
        rect_px
    };
    paint_department_header(
        painter,
        ui,
        object,
        header_rect,
        process_count,
        radius,
        !is_revealed,
        flags,
        zoom,
    );
    painter.rect_stroke(
        rect_px,
        radius,
        Stroke::new(zoom, if is_selected { Color32::WHITE } else { BORDER }),
        StrokeKind::Inside,
    );
    // Акцент находится выше рамки, как ::before с z-index: 2 в CSS.
    style::paint_left_accent(
        painter,
        rect_px,
        radius,
        OBJECT_ACCENT_WIDTH_PX * zoom,
        flags,
        is_selected,
    );
}

fn paint_department_header(
    painter: &Painter,
    ui: &egui::Ui,
    object: &ObjectGeom,
    rect: Rect,
    process_count: usize,
    radius: f32,
    round_bottom: bool,
    flags: StatusFlags,
    zoom: f32,
) {
    if round_bottom {
        let icon = default_icon_for(object.kind, &object.icon);
        let icon_box_size = 92.0 * zoom;
        let icon_size = 52.0 * zoom;
        let title_font = FontId::new(26.0 * zoom, FontFamily::Name("inter_semibold".into()));
        let id_font = FontId::new(
            12.0 * zoom,
            FontFamily::Name("jetbrains_mono_regular".into()),
        );

        style::paint_header_background(painter, rect, radius, true, flags);

        painter.text(
            Pos2::new(rect.max.x - 16.0 * zoom, rect.min.y + 14.0 * zoom),
            Align2::RIGHT_TOP,
            format!("#{}", object.id),
            id_font,
            ID_TEXT,
        );

        let title = format!("{} ({})", object.name, process_count);
        let title_width = rect.width() * 0.86;
        let title_height = 26.0 * zoom * 1.15;
        let gap = 12.0 * zoom;
        let block_height = icon_box_size + gap + title_height;
        let block_top = rect.center().y - block_height / 2.0;
        let icon_box = Rect::from_center_size(
            Pos2::new(rect.center().x, block_top + icon_box_size / 2.0),
            Vec2::splat(icon_box_size),
        );
        let title_pos = Pos2::new(rect.center().x, icon_box.max.y + gap + title_height / 2.0);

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

        let title = ellipsize_to_width(&title, title_width, |text| {
            painter
                .layout_no_wrap(text.to_owned(), title_font.clone(), TEXT)
                .size()
                .x
        });
        painter.text(title_pos, Align2::CENTER_CENTER, title, title_font, TEXT);
        return;
    }

    style::paint_header_background(painter, rect, radius, round_bottom, flags);

    let icon = default_icon_for(object.kind, &object.icon);
    let watermark_size = 58.0 * zoom;
    let watermark_rect = Rect::from_center_size(
        Pos2::new(
            rect.max.x - 46.0 * zoom - watermark_size / 2.0,
            rect.center().y,
        ),
        Vec2::splat(watermark_size),
    );
    let (watermark_color, watermark_alpha) = style::watermark_style(flags, true);
    paint_lucide_rotated(
        ui,
        watermark_rect,
        icon,
        watermark_color,
        watermark_alpha,
        -10.0,
    );

    let icon_size = DEPARTMENT_ICON_SIZE_PX * zoom;
    let icon_rect = Rect::from_center_size(
        Pos2::new(
            rect.min.x + DEPARTMENT_LEFT_PX * zoom + icon_size / 2.0,
            rect.center().y,
        ),
        Vec2::splat(icon_size),
    );
    paint_lucide(ui, icon_rect, icon, style::status_color(flags));

    let title_x = icon_rect.max.x + 9.0 * zoom;
    let id_right = rect.max.x - DEPARTMENT_RIGHT_PX * zoom;
    let id_text = format!("#{}", object.id);
    let id_font = FontId::new(
        12.0 * zoom,
        FontFamily::Name("jetbrains_mono_regular".into()),
    );
    let id_width = painter
        .layout_no_wrap(id_text.clone(), id_font.clone(), ID_TEXT)
        .size()
        .x;
    let title = format!("{} ({})", object.name, process_count);
    let title_font = FontId::new(20.0 * zoom, FontFamily::Name("inter_semibold".into()));
    let title = ellipsize_to_width(
        &title,
        (id_right - id_width - 10.0 * zoom - title_x).max(0.0),
        |text| {
            painter
                .layout_no_wrap(text.to_owned(), title_font.clone(), TEXT)
                .size()
                .x
        },
    );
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

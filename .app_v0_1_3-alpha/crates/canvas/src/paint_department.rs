//! Рисование рамки отдела по CSS спецификации.
//! Отдел: background #1E1E1E, border #373839, border-radius 8px, padding 8px.
//! Шапка: высота 80px, иконка graph-hub, шрифт 22px.
//! Обложка (когда не наведено): фон отдела + центрированная иконка 10 клеток.

use crate::icons::{default_icon_for, paint_lucide};
use crate::paint::constants::{COVER_CONTENT_SCALE, COVER_MAX_WIDTH_CELLS};
use crate::theme::Theme;
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use polygram_core::{ObjectGeom, DynamicState, types::{NodeKind, StatusCode}};
use egui_lucide::Lucide;

/// Нарисовать рамку отдела по CSS спецификации.
/// Когда мышь не наведена — отображается обложка (фон + иконка по центру).
/// Когда наведена — обычный заголовок и содержимое.
pub fn paint_department_frame(
    painter: &Painter,
    ui: &egui::Ui,
    object: &ObjectGeom,
    objects: &[ObjectGeom],
    rect_px: Rect,
    zoom: f32,
    theme: &Theme,
    is_hovered: bool,
    is_selected: bool,
    process_count: usize,
    dynamic: &DynamicState,
) {
    // CSS значения (масштабируются под zoom).
    let corner_radius = 8.0 * zoom;
    let border_width = 1.0 * zoom;
    let header_h = 80.0 * zoom;
    let icon_size = 16.0 * zoom;
    let padding = 8.0 * zoom;
    let gap = 8.0 * zoom;

    if !is_hovered {
        // === Обложка отдела ===
        // Фон полностью перекрывает площадь отдела.
        painter.rect_filled(rect_px, corner_radius, Color32::from_rgb(30, 30, 30));
        // Контур обложки — белый при выделении, иначе #373839.
        let cover_border_color = if is_selected {
            Color32::WHITE
        } else {
            Color32::from_rgb(55, 56, 57)
        };
        painter.rect_stroke(
            rect_px,
            corner_radius,
            Stroke::new(border_width, cover_border_color),
            StrokeKind::Middle,
        );
        // Масштабирование содержимого обложки при отдалении камеры (RTS-принцип):
        // при zoom < 1.0 содержимое увеличивается, чтобы остаться читабельным издалека.
        // Содержимое не ограничено рамкой карточки объекта и может выходить за её пределы.
        // RTS-масштабирование применяется только к отделу.
        let cover_scale = if zoom < 1.0 { 1.0 / zoom } else { 1.0 };
        // Иконка обложки: 10 клеток / 3, строго по центру, белый цвет.
        // Содержимое обложки увеличено в 2 раза, чтобы быть соразмерным площади карточки.
        // Ширина ограничена максимумом в 30 клеток при масштабировании.
        let max_cover_width = COVER_MAX_WIDTH_CELLS * theme.cell_size * zoom;
        let cover_icon_side = (10.0 / 3.0) * theme.cell_size * zoom * cover_scale * COVER_CONTENT_SCALE;
        let cover_icon_side = cover_icon_side.min(max_cover_width);
        let cover_icon = default_icon_for(object.kind, &object.icon);
        let center = rect_px.center();

        // Имя объекта и #ID — в вертикальный стек с иконкой, весь стек
        // центрируется относительно центра обложки.
        let name_sig = format!("{}", object.name);
        let id_sig = format!("#{}", object.id);
        let name_size = 13.0 * zoom * cover_scale * COVER_CONTENT_SCALE;
        let name_size = name_size.min(max_cover_width);
        let id_size = 11.0 * zoom * cover_scale * COVER_CONTENT_SCALE;
        let id_size = id_size.min(max_cover_width);
        let name_color = Color32::WHITE;
        let id_color = Color32::from_rgb(0xA1, 0xA1, 0xAA);
        let gap = 8.0 * zoom * cover_scale * COVER_CONTENT_SCALE;

        let name_font = FontId::new(name_size, FontFamily::Name("inter_semibold".into()));
        let id_font = FontId::new(id_size, FontFamily::Name("inter_medium".into()));
        let pill_h = id_size * 1.4;
        let pill_w = id_sig.len() as f32 * id_size * 0.52 + 8.0 * zoom * cover_scale * COVER_CONTENT_SCALE;
        let pill_w = pill_w.max(id_size * 2.0);
        let pill_w = pill_w.min(max_cover_width);

        // Статус отдела: ожидание и избыток вычисляются независимо по всем вложенным записям.
        // Рекурсивно обходим все вложенные процессы и отделы, как в department_status.
        let mut dept_stack: Vec<&ObjectGeom> = objects
            .iter()
            .filter(|o| o.parent.as_deref() == Some(object.id.as_str()))
            .collect();
        let mut has_expected = false;
        let mut has_surplus = false;
        while let Some(cur) = dept_stack.pop() {
            for e in cur.requests.iter().chain(cur.results.iter()) {
                match dynamic.status[e.ix as usize] {
                    StatusCode::Expected => has_expected = true,
                    StatusCode::Surplus => has_surplus = true,
                    _ => {}
                }
            }
            if cur.kind == NodeKind::Department {
                for o in objects.iter() {
                    if o.parent.as_deref() == Some(cur.id.as_str()) {
                        dept_stack.push(o);
                    }
                }
            }
        }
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
        let pill_radius = 2.0 * zoom * cover_scale * COVER_CONTENT_SCALE;
        let pill_border = Stroke::new(1.0 * zoom * cover_scale * COVER_CONTENT_SCALE, Color32::from_rgb(0x37, 0x38, 0x39));
        painter.rect_filled(
            pill_rect,
            pill_radius,
            Color32::from_rgb(0x25, 0x25, 0x25),
        );
        painter.rect_stroke(
            pill_rect,
            pill_radius,
            pill_border,
            StrokeKind::Middle,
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
        let status_icon_size = status_h;
        let total_w = 2.0 * status_icon_size + status_gap;
        let left_x = center.x - total_w / 2.0;
        let waiting_cx = left_x + status_icon_size / 2.0;
        let surplus_cx = left_x + status_icon_size + status_gap + status_icon_size / 2.0;
        paint_lucide(
            ui,
            Rect::from_center_size(Pos2::new(waiting_cx, status_y), Vec2::splat(status_icon_size)),
            Lucide::Clock,
            waiting_color,
        );
        paint_lucide(
            ui,
            Rect::from_center_size(Pos2::new(surplus_cx, status_y), Vec2::splat(status_icon_size)),
            Lucide::SquareExclamationPoint,
            surplus_color,
        );

        return;
    }

    // Фон отдела #1E1E1E (всегда, без переопределения при наведении).
    painter.rect_filled(rect_px, corner_radius, Color32::from_rgb(30, 30, 30));

    // Контур отдела — белый при выделении, иначе #373839.
    let frame_border_color = if is_selected {
        Color32::WHITE
    } else {
        Color32::from_rgb(55, 56, 57)
    };
    painter.rect_stroke(
        rect_px,
        corner_radius,
        Stroke::new(border_width, frame_border_color),
        StrokeKind::Middle,
    );

    // === Шапка отдела ===
    let header_cy = rect_px.min.y + header_h / 2.0;

    // Иконка типа отдела (graph-hub).
    paint_lucide(
        ui,
        Rect::from_center_size(Pos2::new(rect_px.min.x + padding + icon_size / 2.0, header_cy), Vec2::splat(icon_size)),
        default_icon_for(NodeKind::Department, &object.icon),
        theme.text,
    );

    // Название отдела: "{Имя} ({Кол. проц})".
    let title = format!("'{}' ({})", object.name, process_count);
    let title_x = rect_px.min.x + padding + icon_size + gap;
    painter.text(
        Pos2::new(title_x, header_cy),
        Align2::LEFT_CENTER,
        &title,
        FontId::new(22.0 * zoom, FontFamily::Proportional),
        theme.text,
    );

    // #ID отдела (справа, до иконок статуса).
    let id_right = rect_px.max.x - padding - 2.0 * icon_size - 2.0 * gap;
    let id_text = format!("#{}", object.id);
    painter.text(
        Pos2::new(id_right, header_cy),
        Align2::RIGHT_CENTER,
        &id_text,
        FontId::new(22.0 * zoom, FontFamily::Proportional),
        theme.text_muted,
    );

    // Ожидание и избыток отдела вычисляются независимо по всем вложенным записям.
    let mut dept_stack: Vec<&ObjectGeom> = objects
        .iter()
        .filter(|o| o.parent.as_deref() == Some(object.id.as_str()))
        .collect();
    let mut has_expected = false;
    let mut has_surplus = false;
    while let Some(cur) = dept_stack.pop() {
        for e in cur.requests.iter().chain(cur.results.iter()) {
            match dynamic.status[e.ix as usize] {
                StatusCode::Expected => has_expected = true,
                StatusCode::Surplus => has_surplus = true,
                _ => {}
            }
        }
        if cur.kind == NodeKind::Department {
            for o in objects.iter() {
                if o.parent.as_deref() == Some(cur.id.as_str()) {
                    dept_stack.push(o);
                }
            }
        }
    }
    let waiting_color = if has_expected { theme.status_deficit } else { Color32::from_rgb(77, 77, 77) };
    let surplus_color = if has_surplus { theme.status_warning } else { Color32::from_rgb(77, 77, 77) };

    // Иконка Ожидание (clock-exclamation-point) — перед иконкой избытка.
    let surplus_cx = rect_px.max.x - padding - icon_size / 2.0;
    let waiting_cx = surplus_cx - icon_size - gap;
    paint_lucide(
        ui,
        Rect::from_center_size(Pos2::new(waiting_cx, header_cy), Vec2::splat(icon_size)),
        Lucide::Clock,
        waiting_color,
    );

    // Иконка Избыток (square-exclamation-point) — крайнюю справа.
    paint_lucide(
        ui,
        Rect::from_center_size(Pos2::new(surplus_cx, header_cy), Vec2::splat(icon_size)),
        Lucide::SquareExclamationPoint,
        surplus_color,
    );
}

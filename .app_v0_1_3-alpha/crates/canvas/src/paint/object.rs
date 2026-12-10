//! Рисование объекта "Процесс" на холсте.
//! Реализует динамическую геометрию по CSS спецификации:
//! Процесс растягивается под контейнеры, Контейнер растягивается под показатели.
//!
//! Декомпозирован по модулям:
//! - `cover`         — обложка процесса (когда не наведено)
//! - `process_header` — шапка процесса (иконка, название, #ID, статусы)

use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use polygram_core::types::Direction;
use polygram_core::{DynamicState, EntryGeom, ObjectGeom, StatusCode};
use std::collections::HashSet;

use crate::icons::paint_lucide;
use crate::paint::constants::{
    CONTAINER_BORDER_RADIUS_PX, CONTAINER_HEADER_H_PX, CONTAINER_PADDING_PX, GAP_PX, ICON_SIZE_PX,
    PROCESS_BORDER_RADIUS_PX, PROCESS_HEADER_H_PX, PROCESS_PADDING_PX, ROW_BORDER_RADIUS_PX,
    ROW_H_PX, ROW_PADDING_X_PX,
};
use crate::paint::cover::paint_process_cover;
use crate::paint::cover_geometry::should_show_cover;
use crate::paint::process_header::paint_process_header;
use crate::paint::status::worst_status;
use crate::status_label_ru;
use egui_lucide::Lucide;

/// Результат отрисовки процесса: общая высота карточки и все горячие зоны.
pub struct ProcessPaintResult {
    /// Общая высота карточки процесса в пикселях (при текущем zoom).
    pub total_height: f32,
    /// Горячие зоны добавления показателя (id объекта, направление, экранный rect).
    pub add_hotspots: Vec<(String, Direction, Rect)>,
    /// Горячие зоны кнопки меню контейнера (id объекта, направление, экранный rect кнопки ≡).
    pub menu_hotspots: Vec<(String, Direction, Rect)>,
    /// Горячие зоны строк показателей для перетаскивания (id объекта, направление, имя показателя, экранный rect строки).
    pub drag_hotspots: Vec<(String, Direction, String, Rect)>,
    /// Горячие зоны заголовка контейнера (id объекта, направление, экранный rect шапки).
    pub header_hotspots: Vec<(String, Direction, Rect)>,
    /// Кнопка «Да» уведомления о наложении нажата.
    pub overlap_confirm: bool,
}

/// Вычислить общую высоту процесса в пикселях (при заданном zoom и ширине карточки).
pub fn process_total_height(
    object: &ObjectGeom,
    _dynamic: &DynamicState,
    zoom: f32,
    _card_w: f32,
) -> f32 {
    let padding = PROCESS_PADDING_PX * zoom;
    let gap = GAP_PX * zoom;
    let header_h = PROCESS_HEADER_H_PX * zoom;
    let container_header_h = CONTAINER_HEADER_H_PX * zoom;
    let row_h = ROW_H_PX * zoom;
    let container_padding = CONTAINER_PADDING_PX * zoom;

    let req_container_h = container_total_height(
        object.requests.len(),
        container_header_h,
        row_h,
        gap,
        container_padding,
    );
    let result_container_h = container_total_height(
        object.results.len(),
        container_header_h,
        row_h,
        gap,
        container_padding,
    );

    padding + header_h + gap + req_container_h + gap + result_container_h + padding
}

/// Вычислить общую высоту контейнера: шапка + строки показателя + gap между строками + паддинги.
/// Для пустого контейнера добавляется строка "+ Добавить показатель" (row_h).
fn container_total_height(
    n_entries: usize,
    header_h: f32,
    row_h: f32,
    gap: f32,
    padding: f32,
) -> f32 {
    if n_entries == 0 {
        padding + header_h + row_h + padding
    } else {
        padding + header_h + n_entries as f32 * row_h + (n_entries - 1) as f32 * gap + padding
    }
}

/// Вычислить высоту Контейнера в пикселях при текущем масштабе.
pub fn container_height(entries: usize, zoom: f32) -> f32 {
    container_total_height(
        entries,
        CONTAINER_HEADER_H_PX * zoom,
        ROW_H_PX * zoom,
        GAP_PX * zoom,
        CONTAINER_PADDING_PX * zoom,
    )
}

/// Высокопроизводительный процедурный рендер объекта "Процесс" по динамической CSS-геометрии.
/// Карточка: заголовок (Имя + #ID + ◆) → контейнер Запрос → контейнер Результат.
/// Каждый контейнер: шапка (LABEL (N) СТАТУС + ◆) + строки показателя.
/// Процесс растягивается под высоту контейнеров, Контейнер растягивается под количество показателей.
/// Возвращает общую высоту карточки и все горячие зоны.
pub fn paint_process(
    ui: &egui::Ui,
    painter: &Painter,
    object: &ObjectGeom,
    dynamic: &DynamicState,
    theme: &crate::Theme,
    ox: f32,
    oy: f32,
    card_w: f32,
    parent_card_width: Option<f32>,
    zoom: f32,
    mouse_pos: Option<Pos2>,
    is_selected: bool,
    is_overlap: bool,
    overlap_target_cell: Option<(i32, i32)>,
    highlighted_entries: &std::collections::HashSet<u32>,
    selected_container: Option<Direction>,
) -> ProcessPaintResult {
    let mut add_hotspots: Vec<(String, Direction, Rect)> = Vec::new();
    let mut menu_hotspots: Vec<(String, Direction, Rect)> = Vec::new();
    let mut header_hotspots: Vec<(String, Direction, Rect)> = Vec::new();
    let mut drag_hotspots: Vec<(String, Direction, String, Rect)> = Vec::new();

    // CSS константы (масштабируются под zoom).
    let padding = PROCESS_PADDING_PX * zoom;
    let gap = GAP_PX * zoom;
    let header_h = PROCESS_HEADER_H_PX * zoom;
    let container_header_h = CONTAINER_HEADER_H_PX * zoom;
    let row_h = ROW_H_PX * zoom;
    let icon_size = ICON_SIZE_PX * zoom;
    let container_padding = CONTAINER_PADDING_PX * zoom;
    let process_radius = PROCESS_BORDER_RADIUS_PX * zoom;

    let total_height = process_total_height(object, dynamic, zoom, card_w);

    let card_rect = Rect::from_min_size(Pos2::new(ox, oy), Vec2::new(card_w, total_height));

    // Обложка процесса показывается только без наведения и выделения.
    let is_hovered = mouse_pos.map_or(false, |p| card_rect.contains(p));
    if should_show_cover(is_hovered, is_selected) {
        paint_process_cover(
            painter,
            ui,
            object,
            card_rect,
            parent_card_width,
            process_radius,
            zoom,
            theme,
            is_selected,
            dynamic,
        );

        // Уведомление о наложении — визуальное состояние карточки, поверх обложки.
        let mut overlap_confirm = false;
        if is_overlap {
            if let Some((tx, ty)) = overlap_target_cell {
                overlap_confirm =
                    paint_overlap_notification(painter, ui, card_rect, process_radius, zoom);
                let _ = (tx, ty);
            }
        }

        return ProcessPaintResult {
            total_height,
            add_hotspots: Vec::new(),
            menu_hotspots: Vec::new(),
            drag_hotspots: Vec::new(),
            header_hotspots: Vec::new(),
            overlap_confirm,
        };
    }

    // Фон карточки процесса #202020.
    painter.rect_filled(card_rect, process_radius, Color32::from_rgb(32, 32, 32));

    // Граница карточки процесса — белый при выделении, иначе #373839.
    let border_color = if is_selected {
        Color32::WHITE
    } else {
        Color32::from_rgb(55, 56, 57)
    };
    let border_width = 1.0 * zoom;
    painter.rect_stroke(
        card_rect,
        process_radius,
        Stroke::new(border_width, border_color),
        StrokeKind::Middle,
    );

    // === Шапка процесса ===
    let _process_status = paint_process_header(
        painter, ui, object, dynamic, theme, ox, oy, header_h, card_w, zoom, padding, icon_size,
        gap,
    );

    // === Контейнеры ===
    let container_x = ox + padding;
    let container_w = card_w - 2.0 * padding;

    let mut y = oy + padding + header_h + gap;

    // Контейнер ЗАПРОС.
    let req_container_h = container_total_height(
        object.requests.len(),
        container_header_h,
        row_h,
        gap,
        container_padding,
    );
    let req_rect = Rect::from_min_size(
        Pos2::new(container_x, y),
        Vec2::new(container_w, req_container_h),
    );
    paint_metric_container(
        ui,
        painter,
        object,
        dynamic,
        theme,
        zoom,
        mouse_pos,
        Direction::Request,
        &object.requests,
        req_rect,
        container_header_h,
        row_h,
        gap,
        container_padding,
        &mut add_hotspots,
        &mut menu_hotspots,
        &mut header_hotspots,
        &mut drag_hotspots,
        highlighted_entries,
        selected_container == Some(Direction::Request),
    );
    y += req_container_h + gap;

    // Контейнер РЕЗУЛЬТАТ.
    let result_container_h = container_total_height(
        object.results.len(),
        container_header_h,
        row_h,
        gap,
        container_padding,
    );
    let result_rect = Rect::from_min_size(
        Pos2::new(container_x, y),
        Vec2::new(container_w, result_container_h),
    );
    paint_metric_container(
        ui,
        painter,
        object,
        dynamic,
        theme,
        zoom,
        mouse_pos,
        Direction::Result,
        &object.results,
        result_rect,
        container_header_h,
        row_h,
        gap,
        container_padding,
        &mut add_hotspots,
        &mut menu_hotspots,
        &mut header_hotspots,
        &mut drag_hotspots,
        highlighted_entries,
        selected_container == Some(Direction::Result),
    );

    // Уведомление о наложении — визуальное состояние карточки, поверх содержимого.
    let mut overlap_confirm = false;
    if is_overlap {
        if overlap_target_cell.is_some() {
            overlap_confirm =
                paint_overlap_notification(painter, ui, card_rect, process_radius, zoom);
        }
    }

    ProcessPaintResult {
        total_height,
        add_hotspots,
        menu_hotspots,
        drag_hotspots,
        header_hotspots,
        overlap_confirm,
    }
}

/// Отрисовать контейнер показателей: шапка + строки.
fn paint_metric_container(
    ui: &egui::Ui,
    painter: &Painter,
    object: &ObjectGeom,
    dynamic: &DynamicState,
    theme: &crate::Theme,
    zoom: f32,
    mouse_pos: Option<Pos2>,
    dir: Direction,
    entries: &[EntryGeom],
    container_rect: Rect,
    container_header_h: f32,
    row_h: f32,
    gap: f32,
    padding: f32,
    add_hotspots: &mut Vec<(String, Direction, Rect)>,
    menu_hotspots: &mut Vec<(String, Direction, Rect)>,
    header_hotspots: &mut Vec<(String, Direction, Rect)>,
    drag_hotspots: &mut Vec<(String, Direction, String, Rect)>,
    highlighted_entries: &HashSet<u32>,
    container_is_selected: bool,
) {
    let cx = container_rect.min.x;
    let cy = container_rect.min.y;
    let cw = container_rect.width();
    let icon_size = ICON_SIZE_PX * zoom;
    let row_pad = ROW_PADDING_X_PX * zoom;

    // Фон контейнера #222222.
    let container_radius = CONTAINER_BORDER_RADIUS_PX * zoom;
    painter.rect_filled(
        container_rect,
        container_radius,
        Color32::from_rgb(34, 34, 34),
    );

    // Граница контейнера — белая при стандартном выделении, иначе #373839.
    painter.rect_stroke(
        container_rect,
        container_radius,
        Stroke::new(
            1.0 * zoom,
            if container_is_selected {
                Color32::WHITE
            } else {
                Color32::from_rgb(55, 56, 57)
            },
        ),
        StrokeKind::Middle,
    );

    // === Шапка контейнера ===
    let header_rect = Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(cw, container_header_h));
    let header_cy = cy + container_header_h / 2.0;

    // Текст шапки: "ЗАПРОС (N) СТАТУС" / "РЕЗУЛЬТАТ (N) СТАТУС".
    let label = match dir {
        Direction::Request => "ЗАПРОС",
        Direction::Result => "РЕЗУЛЬТАТ",
    };
    let status = worst_status(entries, dynamic);
    let status_text = status_label_ru(status, dir);
    // Ожидание и избыток вычисляются независимо, чтобы оба индикатора горели одновременно.
    let has_expected = entries
        .iter()
        .any(|e| dynamic.status[e.ix as usize] == StatusCode::Expected);
    let has_surplus = entries
        .iter()
        .any(|e| dynamic.status[e.ix as usize] == StatusCode::Surplus);
    let container_type_color = if has_expected {
        theme.status_deficit
    } else if has_surplus {
        theme.status_warning
    } else {
        theme.text_muted
    };
    let container_waiting_color = if has_expected {
        theme.status_deficit
    } else {
        Color32::from_rgb(77, 77, 77)
    };
    let container_surplus_color = if has_surplus {
        theme.status_warning
    } else {
        Color32::from_rgb(77, 77, 77)
    };
    let header_text = format!("{} ({}) {}", label, entries.len(), status_text);

    // Иконка типа контейнера: Запрос → clipboard-list, Результат → package-check.
    let container_icon = match dir {
        Direction::Request => Lucide::ClipboardList,
        Direction::Result => Lucide::PackageCheck,
    };
    paint_lucide(
        ui,
        Rect::from_center_size(
            Pos2::new(cx + padding + icon_size / 2.0, header_cy),
            Vec2::splat(icon_size),
        ),
        container_icon,
        container_type_color,
    );

    // Текст шапки: после иконки типа + gap.
    let header_text_x = cx + padding + icon_size + 8.0 * zoom;
    painter.text(
        Pos2::new(header_text_x, header_cy),
        Align2::LEFT_CENTER,
        &header_text,
        FontId::new(18.0 * zoom, FontFamily::Proportional),
        theme.text,
    );

    // Иконка Ожидание (clock-exclamation-point) — перед иконкой избытка.
    // Справа: padding + surplus_icon + gap + waiting_icon + gap
    let surplus_cx = cx + cw - padding - icon_size / 2.0;
    let waiting_cx = surplus_cx - icon_size - gap;
    paint_lucide(
        ui,
        Rect::from_center_size(Pos2::new(waiting_cx, header_cy), Vec2::splat(icon_size)),
        Lucide::Clock,
        container_waiting_color,
    );

    // Иконка Избыток (square-exclamation-point) — крайнюю справа.
    paint_lucide(
        ui,
        Rect::from_center_size(Pos2::new(surplus_cx, header_cy), Vec2::splat(icon_size)),
        Lucide::SquareExclamationPoint,
        container_surplus_color,
    );

    // Горячая зона кнопки меню ≡ (слева, поверх иконки типа).
    let menu_rect = Rect::from_min_size(
        Pos2::new(cx + padding, cy + padding),
        Vec2::new(32.0 * zoom, container_header_h - 2.0 * padding),
    );
    menu_hotspots.push((object.id.clone(), dir, menu_rect));
    header_hotspots.push((object.id.clone(), dir, header_rect));

    // === Показатели (строки) ===
    let mut row_y = cy + padding + container_header_h;

    for entry in entries.iter() {
        // Строка показателя: от container_x + padding, ширина container_w - 2*padding.
        let row_left = cx + padding;
        let row_right = cx + cw - padding;
        let row_rect = Rect::from_min_size(
            Pos2::new(row_left, row_y),
            Vec2::new(cw - 2.0 * padding, row_h),
        );
        let row_hovered = mouse_pos.map_or(false, |pos| row_rect.contains(pos));

        // Фон строки показателя #252525 (всегда).
        painter.rect_filled(
            row_rect,
            row_border_rad(zoom),
            Color32::from_rgb(37, 37, 37),
        );

        // Граница строки: белая при подсветке, иначе #373839.
        let row_is_highlighted = highlighted_entries.contains(&entry.ix);
        let row_border_color = if row_is_highlighted {
            Color32::WHITE
        } else {
            Color32::from_rgb(55, 56, 57)
        };
        let row_border_width = 1.0 * zoom;
        painter.rect_stroke(
            row_rect,
            row_border_rad(zoom),
            Stroke::new(row_border_width, row_border_color),
            StrokeKind::Middle,
        );

        let cy_row = row_rect.center().y;

        // Цвет иконок строки по статусу показателя.
        let status = dynamic.status[entry.ix as usize];
        let (type_color, waiting_color, surplus_color) = match status {
            StatusCode::Expected => (
                theme.status_deficit,
                theme.status_deficit,
                Color32::from_rgb(77, 77, 77),
            ),
            StatusCode::Surplus => (
                theme.status_warning,
                Color32::from_rgb(77, 77, 77),
                theme.status_warning,
            ),
            _ => (
                theme.text_muted,
                Color32::from_rgb(77, 77, 77),
                Color32::from_rgb(77, 77, 77),
            ),
        };

        // Content area: после left padding (16px) и перед right padding (16px).
        let content_left = row_left + row_pad; // +16px от левого края строки
        let content_right = row_right - row_pad; // -16px от правого края строки

        // Иконка типа показателя — слева, по левому краю контент-зоны.
        let icon_cx = content_left + icon_size / 2.0;
        paint_lucide(
            ui,
            Rect::from_center_size(Pos2::new(icon_cx, cy_row), Vec2::splat(icon_size)),
            Lucide::List,
            type_color,
        );

        // Имя показателя — начинается после иконки + gap.
        let name_x = content_left + icon_size + gap;
        painter.text(
            Pos2::new(name_x, cy_row),
            Align2::LEFT_CENTER,
            &entry.title,
            FontId::new(16.0 * zoom, FontFamily::Proportional),
            if row_hovered {
                theme.text
            } else {
                theme.text_muted
            },
        );

        // Значение + единица — справа, перед иконками статуса.
        let unit = if entry.unit.is_empty() {
            String::new()
        } else {
            format!(" {}", entry.unit)
        };
        let value_text = match dir {
            Direction::Request if !entry.value.is_null() => format!(
                "{:.0} / {:.0}{}",
                entry.value, dynamic.required[entry.ix as usize], unit
            ),
            Direction::Request => {
                format!("{:.0}{}", dynamic.required[entry.ix as usize], unit)
            }
            Direction::Result => format!("{:.0}{}", entry.value, unit),
        };

        // Правый край значения: от content_right отсчитываем surplus+gap+waiting+gap.
        let value_right = content_right - icon_size - gap - icon_size - gap;
        painter.text(
            Pos2::new(value_right, cy_row),
            Align2::RIGHT_CENTER,
            &value_text,
            FontId::new(16.0 * zoom, FontFamily::Proportional),
            if row_hovered {
                theme.text
            } else {
                theme.text_muted
            },
        );

        // Иконка Ожидание (clock-exclamation-point).
        let waiting_cx = content_right - icon_size - gap - icon_size / 2.0;
        paint_lucide(
            ui,
            Rect::from_center_size(Pos2::new(waiting_cx, cy_row), Vec2::splat(icon_size)),
            Lucide::Clock,
            waiting_color,
        );

        // Иконка Избыток (square-exclamation-point) — крайнюю справа.
        let surplus_cx = content_right - icon_size / 2.0;
        paint_lucide(
            ui,
            Rect::from_center_size(Pos2::new(surplus_cx, cy_row), Vec2::splat(icon_size)),
            Lucide::SquareExclamationPoint,
            surplus_color,
        );

        // Горячая зона перетаскивания строки.
        drag_hotspots.push((object.id.clone(), dir, entry.name.clone(), row_rect));

        row_y += row_h + gap;
    }

    // Строка "+ Добавить показатель" только если контейнер пуст.
    // Стилизуется как строка показателя: рамка, паддинг, текст по центру.
    let show_add = entries.is_empty();
    if show_add {
        let add_rect = Rect::from_min_size(
            Pos2::new(cx + padding, row_y),
            Vec2::new(cw - 2.0 * padding, row_h),
        );
        let add_hovered = mouse_pos.map_or(false, |pos| add_rect.contains(pos));

        // Фон строки "+ Добавить показатель" #252525 (всегда).
        painter.rect_filled(
            add_rect,
            row_border_rad(zoom),
            Color32::from_rgb(37, 37, 37),
        );

        // Граница строки #373839 (всегда).
        painter.rect_stroke(
            add_rect,
            row_border_rad(zoom),
            Stroke::new(1.0 * zoom, Color32::from_rgb(55, 56, 57)),
            StrokeKind::Middle,
        );

        let cy_row = add_rect.center().y;

        // Текст "+ Добавить показатель" — по центру строки.
        painter.text(
            Pos2::new(add_rect.center().x, cy_row),
            Align2::CENTER_CENTER,
            "+ Добавить показатель",
            FontId::new(16.0 * zoom, FontFamily::Proportional),
            if add_hovered {
                theme.text
            } else {
                theme.text_muted
            },
        );

        add_hotspots.push((object.id.clone(), dir, add_rect));
    }
}

fn row_border_rad(zoom: f32) -> f32 {
    ROW_BORDER_RADIUS_PX * zoom
}

/// Нарисовать пунктирный прямоугольник вокруг `rect` со скруглёнными углами.
/// Сегменты рисуются по часовой стрелке: нижний, правый, верхний, левый.
pub fn paint_dashed_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    color: Color32,
    stroke_width: f32,
    dash_len: f32,
    gap_len: f32,
) {
    let stroke = Stroke::new(stroke_width, color);
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);

    let draw_dashed = |painter: &Painter, from: Pos2, to: Pos2, stroke: Stroke| {
        let dir = (to - from).normalized();
        let length = (to - from).length();
        let mut dist = 0.0;
        while dist < length {
            let end = (dist + dash_len).min(length);
            painter.line_segment([from + dir * dist, from + dir * end], stroke);
            dist = end + gap_len;
        }
    };

    // Нижняя сторона: слева направо.
    draw_dashed(
        painter,
        Pos2::new(rect.min.x + r, rect.max.y),
        Pos2::new(rect.max.x - r, rect.max.y),
        stroke,
    );
    // Правая сторона: снизу вверх.
    draw_dashed(
        painter,
        Pos2::new(rect.max.x, rect.max.y - r),
        Pos2::new(rect.max.x, rect.min.y + r),
        stroke,
    );
    // Верхняя сторона: справа налево.
    draw_dashed(
        painter,
        Pos2::new(rect.max.x - r, rect.min.y),
        Pos2::new(rect.min.x + r, rect.min.y),
        stroke,
    );
    // Левая сторона: сверху вниз.
    draw_dashed(
        painter,
        Pos2::new(rect.min.x, rect.min.y + r),
        Pos2::new(rect.min.x, rect.max.y - r),
        stroke,
    );
}

/// Отрисовать уведомление о наложении как визуальное состояние карточки.
/// Фон (#222222 + обводка #373839) полностью перекрывает площадь карточки,
/// как у обложки. Возвращает `true`, если нажата кнопка «Переместить».
fn paint_overlap_notification(
    painter: &Painter,
    ui: &egui::Ui,
    card_rect: Rect,
    _process_radius: f32,
    zoom: f32,
) -> bool {
    let button_text = "Переместить";

    let button_font = FontId::new(12.0 * zoom, FontFamily::Proportional);

    // Фон полностью перекрывает площадь карточки, как у обложки.
    painter.rect_filled(card_rect, 0.0, Color32::from_rgb(0x22, 0x22, 0x22));
    painter.rect_stroke(
        card_rect,
        0.0,
        Stroke::new(1.0 * zoom, Color32::from_rgb(0x37, 0x38, 0x39)),
        StrokeKind::Middle,
    );

    // Жёлтый пунктирный контур — часть уведомления, на слое выше фона.
    let dash_len = 8.0 * zoom;
    let gap = 4.0 * zoom;
    paint_dashed_rect(
        painter,
        card_rect,
        0.0,
        Color32::YELLOW,
        2.0 * zoom,
        dash_len,
        gap,
    );

    // Кнопка «Переместить» — ровно по центру карточки, масштабируется при зуме.
    let button_w = 120.0 * zoom;
    let button_h = 34.0 * zoom;
    let button_rect = Rect::from_center_size(card_rect.center(), Vec2::new(button_w, button_h));

    painter.rect_filled(button_rect, 4.0 * zoom, Color32::from_rgb(0xFF, 0xFF, 0xFF));
    painter.rect_stroke(
        button_rect,
        4.0 * zoom,
        Stroke::new(1.0 * zoom, Color32::from_rgb(0xFF, 0xFF, 0xFF)),
        StrokeKind::Middle,
    );
    painter.text(
        button_rect.center(),
        Align2::CENTER_CENTER,
        button_text,
        button_font,
        Color32::from_rgb(0x1E, 0x1E, 0x1E),
    );

    // Hit test кнопки.
    let response = ui.interact(
        button_rect,
        ui.scope_id().with("overlap_confirm_button"),
        egui::Sense::click(),
    );
    response.clicked()
}

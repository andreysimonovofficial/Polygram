//! Рендер процесса и его групп показателей по CSS-референсу «Фоновый силуэт».

use std::collections::HashSet;

use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use polygram_core::types::Direction;
use polygram_core::{DynamicState, EntryGeom, ObjectGeom};

use crate::paint::constants::{
    CONTAINER_BORDER_RADIUS_PX, GROUP_GAP_PX, GROUP_LABEL_H_PX, OBJECT_ACCENT_WIDTH_PX,
    PROCESS_BODY_BOTTOM_PX, PROCESS_BODY_LEFT_PX, PROCESS_BODY_RIGHT_PX, PROCESS_BODY_TOP_PX,
    PROCESS_BORDER_RADIUS_PX, PROCESS_HEADER_H_PX, ROW_GAP_PX, ROW_H_PX,
};
use crate::paint::container::paint_container_header;
use crate::paint::cover::paint_process_cover;
use crate::paint::cover_geometry::should_show_cover;
use crate::paint::process_header::paint_process_header;
use crate::paint::row::{paint_add_row, paint_metric_row};
use crate::paint::status::StatusFlags;
use crate::paint::style;

/// Результат отрисовки процесса: общая высота карточки и все горячие зоны.
pub struct ProcessPaintResult {
    /// Общая высота карточки процесса в пикселях при текущем zoom.
    pub total_height: f32,
    /// Горячие зоны добавления показателя.
    pub add_hotspots: Vec<(String, Direction, Rect)>,
    /// Горячие зоны меню контейнера.
    pub menu_hotspots: Vec<(String, Direction, Rect)>,
    /// Горячие зоны перетаскивания строк.
    pub drag_hotspots: Vec<(String, Direction, String, Rect)>,
    /// Горячие зоны подписей контейнеров.
    pub header_hotspots: Vec<(String, Direction, Rect)>,
    /// Нажата кнопка уведомления о наложении.
    pub overlap_confirm: bool,
}

/// Высота группы: подпись, зазор и строки. Пустая группа содержит строку добавления.
fn group_total_height(n_entries: usize, zoom: f32) -> f32 {
    let rows = n_entries.max(1) as f32;
    (GROUP_LABEL_H_PX + ROW_GAP_PX + rows * ROW_H_PX + (rows - 1.0) * ROW_GAP_PX) * zoom
}

/// Вычислить общую высоту процесса по единой CSS-геометрии.
pub fn process_total_height(
    object: &ObjectGeom,
    _dynamic: &DynamicState,
    zoom: f32,
    _card_w: f32,
) -> f32 {
    (PROCESS_HEADER_H_PX + PROCESS_BODY_TOP_PX + PROCESS_BODY_BOTTOM_PX + GROUP_GAP_PX) * zoom
        + group_total_height(object.requests.len(), zoom)
        + group_total_height(object.results.len(), zoom)
}

/// Вычислить высоту Контейнера как группы внутри процесса.
pub fn container_height(entries: usize, zoom: f32) -> f32 {
    group_total_height(entries, zoom)
}

/// Выделение процесса не дублирует белый акцент и рамку его показателя.
fn process_selection_is_visible(
    object: &ObjectGeom,
    highlighted_entries: &HashSet<u32>,
    is_selected: bool,
) -> bool {
    is_selected
        && !object
            .requests
            .iter()
            .chain(object.results.iter())
            .any(|entry| highlighted_entries.contains(&entry.ix))
}

/// Отрисовать процесс, сохранив все горячие зоны взаимодействия.
#[allow(clippy::too_many_arguments)]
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
    highlighted_entries: &HashSet<u32>,
    selected_container: Option<Direction>,
) -> ProcessPaintResult {
    let mut add_hotspots = Vec::new();
    let mut menu_hotspots = Vec::new();
    let mut header_hotspots = Vec::new();
    let mut drag_hotspots = Vec::new();

    let total_height = process_total_height(object, dynamic, zoom, card_w);
    let card_rect = Rect::from_min_size(Pos2::new(ox, oy), Vec2::new(card_w, total_height));
    let process_radius = PROCESS_BORDER_RADIUS_PX * zoom;
    let flags = StatusFlags::from_object(object, dynamic);
    let selection_visible = process_selection_is_visible(object, highlighted_entries, is_selected);

    let is_hovered = mouse_pos.is_some_and(|position| card_rect.contains(position));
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
        let mut overlap_confirm = false;
        if is_overlap && overlap_target_cell.is_some() {
            overlap_confirm =
                paint_overlap_notification(painter, ui, card_rect, process_radius, zoom);
        }
        return ProcessPaintResult {
            total_height,
            add_hotspots,
            menu_hotspots,
            drag_hotspots,
            header_hotspots,
            overlap_confirm,
        };
    }

    style::paint_card_background(painter, card_rect, process_radius, style::PROCESS_BG, flags);

    let header_rect =
        Rect::from_min_size(card_rect.min, Vec2::new(card_w, PROCESS_HEADER_H_PX * zoom));
    paint_process_header(
        painter,
        ui,
        object,
        header_rect,
        process_radius,
        false,
        flags,
        zoom,
    );

    let body_x = ox + PROCESS_BODY_LEFT_PX * zoom;
    let body_w = card_w - (PROCESS_BODY_LEFT_PX + PROCESS_BODY_RIGHT_PX) * zoom;
    let mut y = header_rect.max.y + PROCESS_BODY_TOP_PX * zoom;

    for (dir, entries) in [
        (Direction::Request, &object.requests),
        (Direction::Result, &object.results),
    ] {
        let group_height = group_total_height(entries.len(), zoom);
        let group_rect = Rect::from_min_size(Pos2::new(body_x, y), Vec2::new(body_w, group_height));
        paint_metric_group(
            painter,
            object,
            dynamic,
            theme,
            zoom,
            mouse_pos,
            dir,
            entries,
            group_rect,
            &mut add_hotspots,
            &mut menu_hotspots,
            &mut header_hotspots,
            &mut drag_hotspots,
            highlighted_entries,
            selected_container == Some(dir),
        );
        y += group_height + GROUP_GAP_PX * zoom;
    }

    style::paint_left_accent(
        painter,
        card_rect,
        process_radius,
        OBJECT_ACCENT_WIDTH_PX * zoom,
        flags,
        selection_visible,
    );
    // Рамка выделения находится выше фона и градиента шапки. При подсвеченном
    // показателе selection_visible = false, поэтому рамка процесса скрыта.
    if selection_visible {
        painter.rect_stroke(
            card_rect,
            process_radius,
            Stroke::new(zoom, Color32::WHITE),
            StrokeKind::Inside,
        );
    }

    let mut overlap_confirm = false;
    if is_overlap && overlap_target_cell.is_some() {
        overlap_confirm = paint_overlap_notification(painter, ui, card_rect, process_radius, zoom);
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

#[allow(clippy::too_many_arguments)]
fn paint_metric_group(
    painter: &Painter,
    object: &ObjectGeom,
    dynamic: &DynamicState,
    theme: &crate::Theme,
    zoom: f32,
    mouse_pos: Option<Pos2>,
    dir: Direction,
    entries: &[EntryGeom],
    group_rect: Rect,
    add_hotspots: &mut Vec<(String, Direction, Rect)>,
    menu_hotspots: &mut Vec<(String, Direction, Rect)>,
    header_hotspots: &mut Vec<(String, Direction, Rect)>,
    drag_hotspots: &mut Vec<(String, Direction, String, Rect)>,
    highlighted_entries: &HashSet<u32>,
    is_selected: bool,
) {
    let label_rect = Rect::from_min_size(
        group_rect.min,
        Vec2::new(group_rect.width(), GROUP_LABEL_H_PX * zoom),
    );
    paint_container_header(painter, label_rect, dir, entries.len(), zoom);
    menu_hotspots.push((object.id.clone(), dir, label_rect));
    header_hotspots.push((object.id.clone(), dir, label_rect));

    let row_height = ROW_H_PX * zoom;
    let mut row_y = label_rect.max.y + ROW_GAP_PX * zoom;
    if entries.is_empty() {
        let row_rect = Rect::from_min_size(
            Pos2::new(group_rect.min.x, row_y),
            Vec2::new(group_rect.width(), row_height),
        );
        let hovered = mouse_pos.is_some_and(|position| row_rect.contains(position));
        paint_add_row(painter, row_rect, zoom, theme, hovered);
        add_hotspots.push((object.id.clone(), dir, row_rect));
    } else {
        for entry in entries {
            let row_rect = Rect::from_min_size(
                Pos2::new(group_rect.min.x, row_y),
                Vec2::new(group_rect.width(), row_height),
            );
            paint_metric_row(
                painter,
                row_rect,
                entry,
                dynamic,
                zoom,
                highlighted_entries.contains(&entry.ix),
                dir,
            );
            drag_hotspots.push((object.id.clone(), dir, entry.name.clone(), row_rect));
            row_y += row_height + ROW_GAP_PX * zoom;
        }
    }

    if is_selected {
        painter.rect_stroke(
            group_rect,
            CONTAINER_BORDER_RADIUS_PX * zoom,
            Stroke::new(zoom, Color32::WHITE),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use polygram_core::layout::Rect as GridRect;
    use polygram_core::types::NodeKind;

    fn process(requests: usize, results: usize) -> ObjectGeom {
        let entry = |ix| EntryGeom {
            ix,
            name: format!("m{ix}"),
            title: format!("m{ix}"),
            value: polygram_core::MetricValue::Null,
            supplied: polygram_core::MetricValue::Null,
            unit: String::new(),
            description: String::new(),
        };
        ObjectGeom {
            ix: 0,
            id: "1".into(),
            name: "Процесс".into(),
            kind: NodeKind::Process,
            rect: GridRect::new(0, 0, 32, 11),
            direction: None,
            requests: (0..requests).map(|ix| entry(ix as u32)).collect(),
            results: (0..results)
                .map(|ix| entry((requests + ix) as u32))
                .collect(),
            parent: None,
            icon: String::new(),
            description: String::new(),
        }
    }

    #[test]
    fn one_row_groups_match_reference_height() {
        let height = process_total_height(&process(1, 1), &DynamicState::default(), 1.0, 512.0);
        assert!((height - 174.05).abs() < 0.001, "{height}");
    }

    #[test]
    fn additional_rows_use_four_pixel_gaps() {
        let one = process_total_height(&process(1, 1), &DynamicState::default(), 1.0, 512.0);
        let two = process_total_height(&process(2, 1), &DynamicState::default(), 1.0, 512.0);
        assert!((two - one - (ROW_H_PX + ROW_GAP_PX)).abs() < 0.001);
    }

    #[test]
    fn highlighted_metric_does_not_turn_parent_process_accent_white() {
        let process = process(1, 1);
        let highlighted = HashSet::from([0]);
        assert!(!process_selection_is_visible(&process, &highlighted, true));
        assert!(process_selection_is_visible(
            &process,
            &HashSet::new(),
            true
        ));
        assert!(!process_selection_is_visible(
            &process,
            &HashSet::new(),
            false
        ));
    }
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

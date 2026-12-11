//! Подпись контейнера как компактной группы внутри тела процесса.

use egui::{Align2, FontFamily, FontId, Painter, Pos2, Rect};
use polygram_core::types::Direction;

use crate::paint::constants::GROUP_LABEL_LEFT_PX;
use crate::paint::style::NEUTRAL;

/// Нарисовать «Запрос (N)» или «Результат (N)» без отдельной карточки и иконок.
pub fn paint_container_header(
    painter: &Painter,
    rect: Rect,
    dir: Direction,
    entries_count: usize,
    zoom: f32,
) {
    let label = match dir {
        Direction::Request => "Запрос",
        Direction::Result => "Результат",
    };
    painter.text(
        Pos2::new(rect.min.x + GROUP_LABEL_LEFT_PX * zoom, rect.center().y),
        Align2::LEFT_CENTER,
        format!("{label} ({entries_count})"),
        FontId::new(11.0 * zoom, FontFamily::Name("inter_medium".into())),
        NEUTRAL,
    );
}

//! Единая геометрия компактных обложек объектов на холсте.

use egui::{Rect, Vec2};

use super::constants::{
    CONTAINER_HEADER_H_PX, CONTAINER_PADDING_PX, GAP_PX, PROCESS_CARD_W_PX, PROCESS_HEADER_H_PX,
    PROCESS_PADDING_PX, ROW_H_PX,
};

/// Ширина фиксированной обложки Отдела совпадает с шириной карточки Процесса.
pub const DEPARTMENT_COVER_WIDTH_PX: f32 = PROCESS_CARD_W_PX;
/// Высота фиксированной обложки Отдела совпадает с высотой пустого Процесса.
pub const DEPARTMENT_COVER_HEIGHT_PX: f32 = PROCESS_PADDING_PX
    + PROCESS_HEADER_H_PX
    + GAP_PX
    + (CONTAINER_PADDING_PX + CONTAINER_HEADER_H_PX + ROW_H_PX + CONTAINER_PADDING_PX)
    + GAP_PX
    + (CONTAINER_PADDING_PX + CONTAINER_HEADER_H_PX + ROW_H_PX + CONTAINER_PADDING_PX)
    + PROCESS_PADDING_PX;

/// Вернуть фиксированную обложку Отдела по центру его раскрытой рамки.
///
/// Размер зависит только от масштаба камеры и не зависит от количества потомков
/// или размеров автоматически вычисленной рамки Отдела.
pub fn department_cover_rect(department_frame: Rect, zoom: f32) -> Rect {
    Rect::from_center_size(
        department_frame.center(),
        Vec2::new(
            DEPARTMENT_COVER_WIDTH_PX * zoom,
            DEPARTMENT_COVER_HEIGHT_PX * zoom,
        ),
    )
}

/// Обложка отображается только для невыделенного объекта без наведения.
pub fn should_show_cover(is_hovered: bool, is_selected: bool) -> bool {
    !is_hovered && !is_selected
}

#[cfg(test)]
mod tests {
    use egui::{pos2, Rect};

    use super::{department_cover_rect, should_show_cover};

    #[test]
    fn department_cover_has_process_size_independent_of_frame() {
        let small = Rect::from_min_size(pos2(10.0, 20.0), egui::Vec2::new(100.0, 100.0));
        let large = Rect::from_min_size(pos2(-300.0, -100.0), egui::Vec2::new(1400.0, 900.0));
        let small_cover = department_cover_rect(small, 1.0);
        let large_cover = department_cover_rect(large, 1.0);

        assert_eq!(small_cover.size(), egui::Vec2::new(512.0, 288.0));
        assert_eq!(large_cover.size(), small_cover.size());
        assert_eq!(small_cover.center(), small.center());
        assert_eq!(large_cover.center(), large.center());
    }

    #[test]
    fn selected_object_never_uses_cover() {
        assert!(should_show_cover(false, false));
        assert!(!should_show_cover(true, false));
        assert!(!should_show_cover(false, true));
        assert!(!should_show_cover(true, true));
    }
}

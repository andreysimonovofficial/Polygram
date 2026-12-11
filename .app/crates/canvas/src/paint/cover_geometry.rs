//! Геометрия обложек объектов на холсте.

use egui::Rect;

/// Обложка Отдела занимает всю карточку, а не центральную уменьшенную область.
pub fn department_cover_rect(department_frame: Rect, _zoom: f32) -> Rect {
    department_frame
}

/// Обложка отображается только для невыделенного объекта без наведения.
pub fn should_show_cover(is_hovered: bool, is_selected: bool) -> bool {
    !is_hovered && !is_selected
}

#[cfg(test)]
mod tests {
    use super::{department_cover_rect, should_show_cover};
    use egui::{pos2, Rect};

    #[test]
    fn department_cover_uses_the_full_department_frame() {
        let small = Rect::from_min_size(pos2(10.0, 20.0), egui::Vec2::new(100.0, 100.0));
        let large = Rect::from_min_size(pos2(-300.0, -100.0), egui::Vec2::new(1400.0, 900.0));
        assert_eq!(department_cover_rect(small, 1.0), small);
        assert_eq!(department_cover_rect(large, 1.0), large);
        assert_eq!(department_cover_rect(large, 0.5), large);
    }

    #[test]
    fn selected_object_never_uses_cover() {
        assert!(should_show_cover(false, false));
        assert!(!should_show_cover(true, false));
        assert!(!should_show_cover(false, true));
        assert!(!should_show_cover(true, true));
    }
}

use egui::{Color32, Rect, Ui, Vec2};
use egui_lucide::Lucide;
use polygram_core::types::NodeKind;

/// Нарисовать иконку Lucide на экране egui. `rect` задаёт размер и положение.
pub fn paint_lucide(ui: &Ui, rect: Rect, icon: Lucide, color: Color32) {
    let image = icon.color(color).size(rect.width()).image();
    image.paint_at(ui, rect);
}

fn watermark_icon(icon: Lucide, color: Color32, size: f32) -> egui_lucide::LucideIcon {
    icon.color(color).size(size)
}

fn watermark_tint(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
}

/// Нарисовать цветную прозрачную иконку Lucide, повёрнутую вокруг центра.
/// SVG запекает полный RGB, а альфа применяется один раз через tint — без
/// повторного premultiply, который превращал водяной знак почти в чёрный.
pub fn paint_lucide_rotated(
    ui: &Ui,
    rect: Rect,
    icon: Lucide,
    color: Color32,
    alpha: u8,
    angle_degrees: f32,
) {
    let image = watermark_icon(icon, color, rect.width()).image();
    let image = if alpha < 255 {
        image.tint(watermark_tint(alpha))
    } else {
        image
    };
    image
        .rotate(angle_degrees.to_radians(), Vec2::splat(0.5))
        .paint_at(ui, rect);
}

/// Вернуть иконку Lucide для объекта или пользовательский вариант.
pub fn default_icon_for(kind: NodeKind, custom: &str) -> Lucide {
    if !custom.is_empty() {
        return Lucide::from_name(custom).unwrap_or_else(|| fallback_icon(kind));
    }
    fallback_icon(kind)
}

fn fallback_icon(kind: NodeKind) -> Lucide {
    match kind {
        NodeKind::Process => Lucide::FileCheck,
        NodeKind::Department => Lucide::TrendingUp,
        _ => Lucide::FileCheck,
    }
}

/// Сопоставить строковое имя варианта Lucide с вариантом enum.
pub fn lucide_by_name(name: &str) -> Lucide {
    Lucide::from_name(name).unwrap_or(Lucide::FileCheck)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_defaults_and_invalid_custom_names_are_consistent() {
        assert_eq!(default_icon_for(NodeKind::Process, ""), Lucide::FileCheck);
        assert_eq!(
            default_icon_for(NodeKind::Department, ""),
            Lucide::TrendingUp
        );
        assert_eq!(
            default_icon_for(NodeKind::Department, "not-an-icon"),
            Lucide::TrendingUp
        );
        assert_eq!(default_icon_for(NodeKind::Process, "users"), Lucide::Users);
    }

    #[test]
    fn watermark_svg_is_opaque_and_alpha_lives_only_in_tint() {
        let icon = watermark_icon(Lucide::FileCheck, Color32::from_rgb(0xF8, 0x71, 0x71), 54.0);
        let svg = icon.svg();
        assert!(svg.contains("#f87171"), "{svg}");
        assert!(
            !svg.contains("rgba("),
            "SVG must not apply alpha twice: {svg}"
        );
        assert_eq!(
            watermark_tint(31).to_srgba_unmultiplied(),
            [255, 255, 255, 31]
        );
    }
}

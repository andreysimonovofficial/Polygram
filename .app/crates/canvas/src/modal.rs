//! Универсальная оболочка модальных окон Polygram.
//! Источник спецификации:
//! Документация/Продукт/Интерфейс/Сущности/Модальные окна/Модальные окна - Оформление.md
//! Затемнение, рамка и цвета окна. Шапка, низ, кнопки и поля живут в `controls.rs` приложения.

use egui::{Color32, Context, CornerRadius, Frame, Margin, Stroke};

// ========== Универсальные параметры модального окна (раздел 1) ==========

/// Фон окна: #1E1E1E.
pub const MODAL_BG: Color32 = Color32::from_rgb(0x1E, 0x1E, 0x1E);
/// Контур (внешняя рамка): 1 px #373839.
pub const MODAL_BORDER: Color32 = Color32::from_rgb(0x37, 0x38, 0x39);
/// Скругление краёв окна: 8 px.
pub const MODAL_RADIUS: u8 = 8;
/// Затемнение фона за окном: 50% (#000000, alpha 50%).
pub const MODAL_OVERLAY_ALPHA: u8 = 128;

// Текст.
/// Цвет основного текста: #FFFFFF.
pub const MODAL_TEXT: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
/// Цвет приглушённого текста: #A1A1AA.
pub const MODAL_TEXT_MUTED: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xAA);

// Интерактивные элементы.
/// Базовый фон интерактивного элемента: #252525.
pub const MODAL_INPUT_BG: Color32 = Color32::from_rgb(0x25, 0x25, 0x25);
/// Фон при наведении/нажатии: #282828.
pub const MODAL_INPUT_HOVER_BG: Color32 = Color32::from_rgb(0x28, 0x28, 0x28);
/// Контур при наведении/нажатии: #4A4A4D.
pub const MODAL_INPUT_HOVER_BORDER: Color32 = Color32::from_rgb(0x4A, 0x4A, 0x4D);

/// Нарисовать полноэкранный оверлей с затемнением 50% под модальным окном.
pub fn paint_overlay(ctx: &Context) {
    let screen_rect = ctx.viewport_rect();
    ctx.layer_painter(egui::LayerId::background()).rect_filled(
        screen_rect,
        0.0,
        Color32::from_black_alpha(MODAL_OVERLAY_ALPHA),
    );
}

/// Универсальная рамка модального окна.
/// Фон #1E1E1E, контур 1 px #373839, скругление 8 px, без внутреннего отступа.
pub fn modal_frame() -> Frame {
    Frame::new()
        .fill(MODAL_BG)
        .stroke(Stroke::new(1.0, MODAL_BORDER))
        .corner_radius(CornerRadius::same(MODAL_RADIUS))
        .inner_margin(Margin::same(0))
}

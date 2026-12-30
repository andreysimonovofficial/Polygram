//! Общие визуальные примитивы Polygram по референсу Stitch.
//!
//! Модуль содержит только оформление: поверхности, типографику, кнопки и иконки.
//! Поведение и состояние приложения остаются в профильных окнах.

use egui::{
    Color32, CornerRadius, FontFamily, Frame, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use egui_lucide::Lucide;
use polygram_canvas::Theme;

use crate::app::icons::paint_lucide_image;

/// Отступы строк в меню карты. Их высота от вида кнопок не зависит.
pub const MENU_PADDING: Vec2 = Vec2::new(8.0, 2.0);

/// Внешняя поверхность окна: #1E1E1E, тонкий контур и радиус 8 px.
pub fn window_frame(theme: &Theme) -> Frame {
    Frame::new()
        .fill(theme.window_bg)
        .stroke(Stroke::new(1.0, theme.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(0))
}

/// Заголовок окна в типографике референса.
pub fn window_title(ui: &mut Ui, theme: &Theme, title: impl Into<String>) -> egui::Response {
    ui.label(
        RichText::new(title)
            .family(FontFamily::Name("inter_semibold".into()))
            .size(16.0)
            .line_height(Some(22.0))
            .color(theme.accent),
    )
}

/// Заголовок группы или карточки.
pub fn section_title(ui: &mut Ui, theme: &Theme, title: impl Into<String>) {
    ui.label(
        RichText::new(title)
            .family(FontFamily::Name("inter_semibold".into()))
            .size(14.0)
            .line_height(Some(18.0))
            .color(theme.accent),
    );
}

/// Основной текст элемента управления.
pub fn label(ui: &mut Ui, theme: &Theme, text: impl Into<String>) -> egui::Response {
    ui.label(RichText::new(text).size(14.0).color(theme.text))
}

/// Вторичная подпись, сохраняющая читаемость на тёмной поверхности.
pub fn muted(ui: &mut Ui, theme: &Theme, text: impl Into<String>) -> egui::Response {
    ui.label(
        RichText::new(text)
            .size(12.0)
            .line_height(Some(14.0))
            .color(theme.text_muted),
    )
}

/// Моноширинное значение показателя или технический путь.
pub fn mono(ui: &mut Ui, theme: &Theme, text: impl Into<String>) -> egui::Response {
    ui.label(
        RichText::new(text)
            .family(FontFamily::Monospace)
            .size(14.0)
            .color(theme.accent),
    )
}

/// Рисует Lucide-иконку заданного размера без интерактивного поведения.
pub fn paint_icon(ui: &Ui, rect: Rect, icon: Lucide, color: Color32) {
    paint_lucide_image(ui, rect, icon, color);
}

/// Маленький круглый индикатор состояния источника.
pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.0, color);
}

/// Иконка источника из ограниченного набора понятных вариантов.
pub fn source_icon(icon: &str) -> Lucide {
    let known = super::sources::catalog::Service::ALL
        .into_iter()
        .find(|service| service.code() == icon);
    if let Some(service) = known {
        return service.icon();
    }
    match icon {
        "database" => Lucide::Database,
        "video" => Lucide::Video,
        "bank" => Lucide::Landmark,
        _ => Lucide::Link,
    }
}

/// Пункт контекстного меню в едином фирменном стиле холста.
pub fn context_menu_item(
    ui: &mut Ui,
    theme: &Theme,
    text: &str,
    icon: Lucide,
    width: f32,
    height: f32,
) -> egui::Response {
    let cursor = ui.cursor();
    let item_rect = Rect::from_min_size(cursor.min, Vec2::new(width, height));
    let response = ui.interact(item_rect, ui.scope_id().with(text), Sense::click());
    let fill = if response.hovered() {
        Color32::from_rgb(52, 52, 52)
    } else {
        theme.menu_item_bg_fill
    };
    ui.painter()
        .rect_filled(item_rect, theme.menu_item_rounding, fill);

    let style = ui.style().clone();
    let font_id = egui::TextStyle::Button.resolve(&style);
    let button_padding = MENU_PADDING;
    let icon_size = 16.0;
    let icon_gap = 8.0;
    let icon_rect = Rect::from_min_size(
        item_rect.min + Vec2::new(button_padding.x, (height - icon_size) / 2.0),
        Vec2::splat(icon_size),
    );
    icon.color(Color32::WHITE)
        .size(icon_size)
        .image()
        .paint_at(ui, icon_rect);

    let galley =
        ui.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_owned(), font_id, Color32::WHITE));
    let text_pos = item_rect.min
        + Vec2::new(
            button_padding.x + icon_size + icon_gap,
            (height - galley.size().y) / 2.0,
        );
    ui.painter().galley(text_pos, galley, Color32::WHITE);
    ui.allocate_space(item_rect.size());
    response
}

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

/// Внешняя поверхность окна: #1E1E1E, тонкий контур и радиус 8 px.
pub fn window_frame(theme: &Theme) -> Frame {
    Frame::new()
        .fill(theme.window_bg)
        .stroke(Stroke::new(1.0, theme.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(0))
}

/// Вложенная панель с выбранным или обычным состоянием.
pub fn panel_frame(theme: &Theme, selected: bool) -> Frame {
    Frame::new()
        .fill(if selected {
            theme.selected_bg
        } else {
            theme.panel_bg
        })
        .stroke(Stroke::new(
            1.0,
            if selected {
                theme.accent
            } else {
                theme.card_border
            },
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
}

/// Рамка строки или поля ввода.
pub fn input_frame(theme: &Theme, selected: bool, hovered: bool) -> Frame {
    let fill = if hovered {
        theme.hover_bg
    } else {
        theme.input_bg
    };
    let border = if selected {
        theme.accent
    } else if hovered {
        theme.border_hover
    } else {
        theme.card_border
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin {
            left: 10,
            top: 6,
            right: 10,
            bottom: 6,
        })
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

/// Перемещает окно только за выделенную область пользовательской шапки.
pub fn drag_window(
    ui: &mut Ui,
    window_id: egui::Id,
    rect: Rect,
    position: &mut Option<[f32; 2]>,
) -> egui::Response {
    let response = ui.interact(rect, window_id.with("custom_title_drag"), Sense::drag());
    if response.dragged() {
        let delta = ui.input(|input| input.pointer.delta());
        let current = (*position).or_else(|| {
            ui.ctx()
                .memory(|memory| memory.area_rect(window_id))
                .map(|rect| [rect.left(), rect.top()])
        });
        if let Some([x, y]) = current {
            *position = Some([x + delta.x, y + delta.y]);
        }
    }
    response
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
    ui.label(RichText::new(text).size(13.0).color(theme.text))
}

/// Вторичная подпись, сохраняющая читаемость на тёмной поверхности.
pub fn muted(ui: &mut Ui, theme: &Theme, text: impl Into<String>) -> egui::Response {
    ui.label(
        RichText::new(text)
            .size(11.0)
            .line_height(Some(14.0))
            .color(theme.text_muted),
    )
}

/// Подпись поля формы.
pub fn field_label(ui: &mut Ui, theme: &Theme, text: impl Into<String>) {
    ui.label(
        RichText::new(text)
            .family(FontFamily::Name("inter_semibold".into()))
            .size(12.0)
            .color(theme.text_muted),
    );
}

/// Моноширинное значение показателя или технический путь.
pub fn mono(ui: &mut Ui, theme: &Theme, text: impl Into<String>) -> egui::Response {
    ui.label(
        RichText::new(text)
            .family(FontFamily::Monospace)
            .size(13.0)
            .color(theme.accent),
    )
}

/// Белая основная кнопка с тёмным текстом.
pub fn primary_button(ui: &mut Ui, theme: &Theme, text: impl Into<String>) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .family(FontFamily::Name("inter_semibold".into()))
                .size(13.0)
                .color(theme.on_accent),
        )
        .fill(theme.accent)
        .stroke(Stroke::new(1.0, theme.accent))
        .corner_radius(CornerRadius::same(4))
        .min_size(Vec2::new(88.0, 32.0)),
    )
}

/// Вторичная кнопка на тёмной поверхности.
pub fn secondary_button(ui: &mut Ui, theme: &Theme, text: impl Into<String>) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .family(FontFamily::Name("inter_medium".into()))
                .size(12.0)
                .color(theme.text_secondary),
        )
        .fill(theme.input_bg)
        .stroke(Stroke::new(1.0, theme.card_border))
        .corner_radius(CornerRadius::same(4))
        .min_size(Vec2::new(72.0, 30.0)),
    )
}

/// Компактная иконка-кнопка 28×28 с состояниями наведения и нажатия.
pub fn icon_button(ui: &mut Ui, theme: &Theme, icon: Lucide, tooltip: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let hovered = response.hovered();
    if hovered || response.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), theme.hover_bg);
    }
    paint_lucide_image(
        ui,
        Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
        icon,
        if hovered { theme.text } else { theme.text_dim },
    );
    response.on_hover_text(tooltip)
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
    match icon {
        "database" => Lucide::Database,
        "video" => Lucide::Video,
        "bank" => Lucide::Landmark,
        _ => Lucide::Link,
    }
}

/// Иконка типа внешнего показателя.
pub fn metric_icon(icon: &str) -> Lucide {
    match icon {
        "money" => Lucide::CircleDollarSign,
        "text" => Lucide::Type,
        "date" => Lucide::Calendar,
        "binary" => Lucide::ToggleLeft,
        _ => Lucide::Hash,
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
    let button_padding = style.spacing.button_padding;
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

/// Пустое состояние списка в приглушённой типографике.
pub fn empty_state(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(text).size(13.0).color(theme.text_dim));
    });
}

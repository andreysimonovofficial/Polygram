//! Кнопки, меню и галочки одного вида для всего приложения.

use egui::{
    containers::menu::{menu_style, MenuButton, MenuConfig},
    Button, Color32, CornerRadius, CursorIcon, PopupCloseBehavior, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetText,
};
use egui_lucide::Lucide;
use polygram_canvas::Theme;

use super::{icons::paint_lucide_image, sidebar::style};

/// Высота обычной кнопки: та же, что у «Отправить» под полем ввода.
const HEIGHT: f32 = 28.0;
/// Высота кнопки внутри строки текста.
const LOW: f32 = 24.0;
/// Отступ текста от рамки поля ввода.
pub const FIELD: egui::Margin = egui::Margin::symmetric(10, 6);
const ICON: f32 = 14.0;
const BOX: f32 = 16.0;

/// Рисует часть интерфейса с изменённым стилем. Раскладка строки при этом не меняется.
fn styled<R>(ui: &mut Ui, change: impl FnOnce(&mut egui::Style), add: impl FnOnce(&mut Ui) -> R) -> R {
    let saved = ui.style().clone();
    change(ui.style_mut());
    let result = add(ui);
    ui.set_style(saved);
    result
}

fn face<'a>(icon: Option<Lucide>, text: RichText) -> Button<'a> {
    let button = match icon {
        Some(icon) => Button::image_and_text(icon.color(Color32::WHITE).size(ICON).image(), text),
        None => Button::new(text),
    };
    button.gap(6.0).image_tint_follows_text_color(true).corner_radius(4.0)
}

fn hand(response: Response) -> Response {
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Главное действие: белая кнопка.
pub fn main_with(ui: &mut Ui, icon: Option<Lucide>, label: &str, enabled: bool, width: f32) -> bool {
    let theme = Theme::dark();
    let paint = |style: &mut egui::Style| {
        let widgets = &mut style.visuals.widgets;
        for (state, fill) in [(&mut widgets.inactive, theme.accent), (&mut widgets.hovered, theme.accent_hover), (&mut widgets.active, theme.accent_hover)] {
            state.weak_bg_fill = fill;
            // Обводка поверх полупрозрачной отключённой кнопки видна как лишняя рамка.
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke.color = theme.on_accent;
        }
    };
    let mut button = face(icon, RichText::new(label).font(style::semibold(12.0))).min_size(Vec2::new(width, HEIGHT));
    if width > 0.0 {
        button = button.left_text(egui::Atoms::default()).right_text(egui::Atoms::default());
    }
    hand(styled(ui, paint, |ui| ui.add_enabled(enabled, button))).clicked()
}

pub fn main_button(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    main_with(ui, None, label, enabled, 0.0)
}

/// Обычное действие. Иконка показывает его смысл без чтения.
pub fn button(ui: &mut Ui, icon: Option<Lucide>, label: &str) -> Response {
    hand(ui.add(face(icon, RichText::new(label).font(style::medium(12.0))).min_size(Vec2::new(0.0, HEIGHT))))
}

pub fn plain_button(ui: &mut Ui, label: &str) -> bool {
    button(ui, None, label).clicked()
}

/// Кнопка внутри строки: ниже и уже обычной.
pub fn low_button(ui: &mut Ui, label: &str) -> bool {
    let low = |style: &mut egui::Style| style.spacing.button_padding = Vec2::new(9.0, 3.0);
    let button = face(None, RichText::new(label).font(style::medium(11.5))).min_size(Vec2::new(0.0, LOW));
    hand(styled(ui, low, |ui| ui.add(button))).clicked()
}

/// Низкая кнопка со своим цветом надписи, например у срока.
pub fn low(ui: &mut Ui, icon: Lucide, text: RichText) -> Response {
    let low = |style: &mut egui::Style| style.spacing.button_padding = Vec2::new(8.0, 3.0);
    let button = face(Some(icon), text).min_size(Vec2::new(0.0, LOW));
    hand(styled(ui, low, |ui| ui.add(button)))
}

/// Приложенное к сообщению: крестик справа убирает его.
pub fn chip(ui: &mut Ui, label: &str) -> Response {
    let text = RichText::new(label).font(style::regular(11.5));
    let button = Button::new((text, Lucide::X.color(Color32::WHITE).size(11.0).image())).gap(6.0).image_tint_follows_text_color(true);
    let low = |style: &mut egui::Style| style.spacing.button_padding = Vec2::new(8.0, 3.0);
    hand(styled(ui, low, |ui| ui.add(button.corner_radius(4.0).min_size(Vec2::new(0.0, LOW)))))
}

/// Квадратная кнопка из одной иконки. Назначение читает подсказка.
pub fn square(ui: &mut Ui, icon: Lucide, hint: &str, side: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let lit = ui.is_enabled() && (response.hovered() || response.has_focus());
    if lit {
        ui.painter().rect_filled(rect, CornerRadius::same(4), Theme::dark().hover_bg);
    }
    paint_lucide_image(ui, Rect::from_center_size(rect.center(), Vec2::splat(ICON)), icon, if lit { style::TEXT } else { style::TEXT_MUTED });
    let label = hint.to_owned();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    hand(response).on_hover_text(hint)
}

/// Вид раскрытого меню: строки высокие, рамок у них нет.
fn menu_config() -> MenuConfig {
    MenuConfig::new().style(|style: &mut egui::Style| {
        menu_style(style);
        style.spacing.button_padding = Vec2::new(10.0, 6.0);
        style.spacing.item_spacing.y = 2.0;
    })
}

/// Кнопка с выбором: стрелка показывает, что откроется список.
pub fn menu(ui: &mut Ui, icon: Option<Lucide>, label: RichText, low: bool, contents: impl FnOnce(&mut Ui)) -> Response {
    let picture = |icon: Lucide, side: f32| icon.color(Color32::WHITE).size(side).image();
    let mut atoms = egui::Atoms::default();
    if let Some(icon) = icon {
        atoms.push_right(picture(icon, ICON));
    }
    atoms.push_right(label);
    atoms.push_right(picture(Lucide::ChevronDown, 12.0));
    let button = Button::new(atoms).gap(6.0).image_tint_follows_text_color(true).corner_radius(4.0);
    let button = button.min_size(Vec2::new(0.0, if low { LOW } else { HEIGHT }));
    let config = menu_config().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let padding = if low { Vec2::new(8.0, 3.0) } else { ui.spacing().button_padding };
    let open = |ui: &mut Ui| MenuButton::from_button(button).config(config).ui(ui, contents).0;
    hand(styled(ui, |style| style.spacing.button_padding = padding, open))
}

/// Стрелка раскрывающегося списка.
fn chevron(ui: &Ui, rect: Rect, icon: Lucide, color: Color32) {
    paint_lucide_image(ui, Rect::from_center_size(rect.center(), Vec2::splat(12.0)), icon, color);
}

/// Выбор одного значения из списка.
pub fn choice(id: impl std::hash::Hash + std::fmt::Debug) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(id)
        .icon(|ui, rect, visuals, _| chevron(ui, rect, Lucide::ChevronDown, visuals.fg_stroke.color))
        .popup_style(menu_config().style)
}

/// Стрелка сворачиваемого раздела.
pub fn fold(ui: &mut Ui, openness: f32, response: &Response) {
    let icon = if openness > 0.5 { Lucide::ChevronDown } else { Lucide::ChevronRight };
    chevron(ui, response.rect, icon, ui.style().interact(response).fg_stroke.color);
}

/// Кнопка «+», которая открывает меню.
pub fn plus_menu(ui: &mut Ui, hint: &str, contents: impl FnOnce(&mut Ui)) {
    let button = square(ui, Lucide::Plus, hint, HEIGHT);
    egui::Popup::menu(&button).style(menu_config().style).show(contents);
}

/// Строка списка во всю ширину: фон виден у выбранной и под указателем.
pub fn list_item(ui: &mut Ui, icon: Option<Lucide>, label: &str, picked: bool) -> Response {
    let button = face(icon, RichText::new(label).font(style::regular(13.0))).selected(picked).frame_when_inactive(picked);
    let button = button.right_text(egui::Atoms::default()).truncate().stroke(Stroke::NONE).min_size(Vec2::new(ui.available_width(), HEIGHT));
    hand(ui.add(button))
}

/// Строка меню. Нажатие закрывает меню.
pub fn menu_item(ui: &mut Ui, icon: Option<Lucide>, label: &str, picked: bool) -> bool {
    let clicked = list_item(ui, icon, label, picked).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn mark(ui: &mut Ui, on: bool, text: WidgetText, round: bool) -> Response {
    const GAP: f32 = 8.0;
    let room = (ui.available_width() - BOX - GAP).max(0.0);
    let text = (!text.is_empty()).then(|| text.into_galley(ui, None, room, egui::TextStyle::Body));
    let words = text.as_ref().map_or(Vec2::ZERO, |text| text.size() + Vec2::new(GAP, 0.0));
    let (rect, response) = ui.allocate_exact_size(Vec2::new(BOX + words.x, words.y.max(20.0)), Sense::click());
    let place = Rect::from_center_size(egui::pos2(rect.left() + BOX / 2.0, rect.center().y), Vec2::splat(BOX));
    let lit = ui.is_enabled() && (response.hovered() || response.has_focus());
    let corner = if round { BOX / 2.0 } else { 4.0 };
    let border = if lit { style::TEXT_MUTED } else { style::TEXT_DIM };
    match (on, round) {
        (true, false) => {
            ui.painter().rect_filled(place, corner, Color32::WHITE);
            paint_lucide_image(ui, place.shrink(2.0), Lucide::Check, Theme::dark().on_accent);
        }
        (true, true) => {
            ui.painter().rect_filled(place, corner, Color32::WHITE);
            ui.painter().circle_filled(place.center(), 3.0, Theme::dark().on_accent);
        }
        (false, _) => {
            ui.painter().rect(place, corner, style::INPUT_BG, Stroke::new(1.0, border), StrokeKind::Inside);
        }
    }
    let name = text.as_ref().map(|text| text.text().to_owned()).unwrap_or_default();
    if let Some(text) = text {
        ui.painter().galley(egui::pos2(place.right() + GAP, rect.center().y - text.size().y / 2.0), text, style::TEXT);
    }
    let role = if round { egui::WidgetType::RadioButton } else { egui::WidgetType::CheckBox };
    response.widget_info(move || egui::WidgetInfo::selected(role, true, on, &name));
    hand(response)
}

/// Галочка. Включённая белая, как в древе при выборе участников.
pub fn checkbox(ui: &mut Ui, on: &mut bool, text: impl Into<WidgetText>) -> Response {
    let mut response = mark(ui, *on, text.into(), false);
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

/// Переключатель списка: выбранный отмечен фоном и рамкой.
pub fn tab(ui: &mut Ui, label: &str, picked: bool) -> bool {
    let button = face(None, RichText::new(label).font(style::medium(12.0))).selected(picked).frame_when_inactive(picked);
    hand(ui.add(button.min_size(Vec2::new(0.0, HEIGHT)))).clicked()
}

/// Выбор одного из нескольких.
pub fn radio(ui: &mut Ui, on: bool, text: impl Into<WidgetText>) -> bool {
    mark(ui, on, text.into(), true).clicked()
}

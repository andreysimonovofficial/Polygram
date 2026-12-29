//! Единственный набор кнопок, полей, списков, галочек и меню.
//!
//! Обычный элемент высотой 32, внутри строки — 24. Углы 4, у окон и меню 8.
//! Элементы egui напрямую разрешены только здесь и в `design.rs`: за этим следит тест внизу.

use egui::{
    containers::menu::{menu_style, MenuButton, MenuConfig},
    Button, Color32, CornerRadius, CursorIcon, Frame, Label, Margin, PopupCloseBehavior, Rect, Response, RichText, Sense, Stroke, StrokeKind,
    TextBuffer, TextEdit, Ui, Vec2, WidgetText,
};
use egui_lucide::Lucide;
use polygram_canvas::Theme;

use super::{icons::paint_lucide_image, sidebar::style};

/// Высота кнопки, поля и строки списка.
pub const HEIGHT: f32 = 32.0;
/// Высота кнопки внутри строки текста.
pub const LOW: f32 = 24.0;
/// Зазор между соседними элементами.
pub const GAP: f32 = 8.0;
/// Отступ текста от рамки поля ввода.
const FIELD: Margin = Margin::symmetric(10, 7);
const ICON: f32 = 16.0;
const PICKED: Color32 = Color32::from_rgb(0x2C, 0x2C, 0x2C);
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
    button.gap(GAP).image_tint_follows_text_color(true).corner_radius(4.0)
}

fn hand(response: Response) -> Response {
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Главное действие: белая кнопка.
pub fn main_with(ui: &mut Ui, icon: Option<Lucide>, label: &str, enabled: bool) -> Response {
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
    let button = face(icon, RichText::new(label).font(style::semibold(14.0))).min_size(Vec2::new(0.0, HEIGHT));
    hand(styled(ui, paint, |ui| ui.add_enabled(enabled, button)))
}

pub fn main_button(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    main_with(ui, None, label, enabled).clicked()
}

/// Главная кнопка, ответ которой нужен целиком.
pub fn main(ui: &mut Ui, label: impl Into<String>) -> Response {
    main_with(ui, None, &label.into(), true)
}

/// Главное действие одной иконкой: белый квадрат.
pub fn main_icon(ui: &mut Ui, icon: Lucide, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(HEIGHT), Sense::click());
    let theme = Theme::dark();
    let lit = response.hovered() || response.has_focus();
    ui.painter().rect_filled(rect, CornerRadius::same(4), if lit { theme.accent_hover } else { theme.accent });
    paint_lucide_image(ui, Rect::from_center_size(rect.center(), Vec2::splat(ICON)), icon, theme.on_accent);
    let label = hint.to_owned();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    hand(response).on_hover_text(hint)
}

/// Обычная кнопка в заданном месте карты.
pub fn place(ui: &mut Ui, rect: Rect, label: &str) -> Response {
    let tight = |style: &mut egui::Style| style.spacing.button_padding.x = 4.0;
    let button = face(None, RichText::new(label).font(style::medium(14.0)));
    hand(styled(ui, tight, |ui| ui.put(rect, button)))
}

/// Обычное действие. Иконка показывает его смысл без чтения.
pub fn button(ui: &mut Ui, icon: Option<Lucide>, label: &str) -> Response {
    hand(ui.add(face(icon, RichText::new(label).font(style::medium(14.0))).min_size(Vec2::new(0.0, HEIGHT))))
}

pub fn plain(ui: &mut Ui, label: impl Into<String>) -> Response {
    button(ui, None, &label.into())
}

pub fn plain_button(ui: &mut Ui, label: &str) -> bool {
    plain(ui, label).clicked()
}

/// Тихое действие без рамки.
pub fn quiet(ui: &mut Ui, icon: Option<Lucide>, label: &str) -> Response {
    let muted = |style: &mut egui::Style| style.visuals.widgets.inactive.fg_stroke.color = style::TEXT_MUTED;
    let button = face(icon, RichText::new(label).font(style::medium(14.0))).frame_when_inactive(false).min_size(Vec2::new(0.0, HEIGHT));
    hand(styled(ui, muted, |ui| ui.add(button)))
}

/// Ссылка внутри текста: подчёркнута, чтобы не путать её с подписью.
pub fn link(ui: &mut Ui, label: impl Into<String>) -> Response {
    let label = label.into();
    let text = RichText::new(&label).font(style::regular(14.0)).color(style::TEXT_SECONDARY).underline();
    let response = ui.add(Label::new(text).wrap().selectable(false).sense(Sense::click()));
    response.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::Link, true, &label));
    hand(response)
}

/// Ссылка на страницу в браузере.
pub fn link_to(ui: &mut Ui, label: impl Into<String>, url: &str) {
    if link(ui, label).on_hover_text(url).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}

/// Кнопка внутри строки: ниже и уже обычной.
pub fn low_button(ui: &mut Ui, label: &str) -> bool {
    let low = |style: &mut egui::Style| style.spacing.button_padding = Vec2::new(10.0, 3.0);
    let button = face(None, RichText::new(label).font(style::medium(12.0))).min_size(Vec2::new(0.0, LOW));
    hand(styled(ui, low, |ui| ui.add(button))).clicked()
}

/// Низкая кнопка со своим цветом надписи, например у срока.
pub fn low(ui: &mut Ui, icon: Lucide, text: RichText) -> Response {
    let low = |style: &mut egui::Style| style.spacing.button_padding = Vec2::new(10.0, 3.0);
    let button = face(Some(icon), text).min_size(Vec2::new(0.0, LOW));
    hand(styled(ui, low, |ui| ui.add(button)))
}

/// Приложенное к сообщению: крестик справа убирает его.
pub fn chip(ui: &mut Ui, label: &str) -> Response {
    let text = RichText::new(label).font(style::regular(12.0));
    let button = Button::new((text, Lucide::X.color(Color32::WHITE).size(12.0).image())).gap(GAP).image_tint_follows_text_color(true);
    let low = |style: &mut egui::Style| style.spacing.button_padding = Vec2::new(10.0, 3.0);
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

/// Иконка, которая остаётся нажатой.
pub fn toggle(ui: &mut Ui, icon: Lucide, hint: &str, on: bool) -> Response {
    let response = self::icon(ui, icon, hint);
    if on {
        ui.painter().rect(response.rect, CornerRadius::same(4), PICKED, Stroke::new(1.0, style::BORDER_FOCUS), StrokeKind::Inside);
        paint_lucide_image(ui, Rect::from_center_size(response.rect.center(), Vec2::splat(ICON)), icon, style::TEXT);
    }
    response
}

/// Иконка обычной высоты.
pub fn icon(ui: &mut Ui, icon: Lucide, hint: &str) -> Response {
    square(ui, icon, hint, HEIGHT)
}

/// Действие поля сообщения: иконка, а пока действие идёт — ещё и слова о нём.
pub fn live(ui: &mut Ui, icon: Lucide, hint: &str, status: Option<&str>) -> Response {
    let Some(status) = status else { return self::icon(ui, icon, hint) };
    let lit = |style: &mut egui::Style| {
        for state in [&mut style.visuals.widgets.inactive, &mut style.visuals.widgets.noninteractive] {
            state.weak_bg_fill = PICKED;
            state.bg_stroke.color = style::BORDER_FOCUS;
            state.fg_stroke.color = style::TEXT;
        }
    };
    let button = face(Some(icon), RichText::new(status).font(style::medium(14.0))).min_size(Vec2::new(0.0, HEIGHT));
    hand(styled(ui, lit, |ui| ui.add(button))).on_hover_text(hint)
}

/// Вид раскрытого меню: строки высокие, рамок у них нет.
fn menu_config() -> MenuConfig {
    MenuConfig::new().style(|style: &mut egui::Style| {
        menu_style(style);
        style.spacing.button_padding = Vec2::new(10.0, 7.0);
        style.spacing.item_spacing.y = 0.0;
        style.spacing.menu_margin = Margin::same(4);
        style.visuals.menu_corner_radius = CornerRadius::same(8);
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
    let button = Button::new(atoms).gap(GAP).image_tint_follows_text_color(true).corner_radius(4.0);
    let button = button.min_size(Vec2::new(0.0, if low { LOW } else { HEIGHT }));
    let config = menu_config().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let padding = if low { Vec2::new(10.0, 3.0) } else { ui.spacing().button_padding };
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

/// Значение в раскрытом списке `choice`.
pub fn option<T: PartialEq>(ui: &mut Ui, value: &mut T, own: T, label: impl Into<String>) -> Response {
    let picked = *value == own;
    let button = face(None, RichText::new(label).font(style::regular(14.0))).selected(picked).frame_when_inactive(picked);
    let button = button.right_text(egui::Atoms::default()).stroke(Stroke::NONE).wrap_mode(egui::TextWrapMode::Extend);
    let mut response = hand(ui.add(button.min_size(Vec2::new(ui.available_width(), HEIGHT))));
    if response.clicked() && !picked {
        *value = own;
        response.mark_changed();
    }
    response
}

/// Сворачиваемый раздел.
pub fn section(title: impl Into<String>) -> egui::CollapsingHeader {
    egui::CollapsingHeader::new(RichText::new(title).font(style::medium(14.0))).icon(fold)
}

/// Стрелка сворачиваемого раздела.
fn fold(ui: &mut Ui, openness: f32, response: &Response) {
    let icon = if openness > 0.5 { Lucide::ChevronDown } else { Lucide::ChevronRight };
    chevron(ui, response.rect, icon, ui.style().interact(response).fg_stroke.color);
}

/// Скрепка поля сообщения: открывает меню вложений.
pub fn attach_menu(ui: &mut Ui, hint: &str, contents: impl FnOnce(&mut Ui)) {
    let button = icon(ui, Lucide::Paperclip, hint);
    egui::Popup::menu(&button).style(menu_config().style).show(contents);
}

/// Строка списка во всю ширину: фон виден у выбранной и под указателем.
pub fn list_item(ui: &mut Ui, icon: Option<Lucide>, label: &str, picked: bool) -> Response {
    let button = face(icon, RichText::new(label).font(style::regular(14.0))).selected(picked).frame_when_inactive(picked);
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
    // Без подписи галочка стоит в строке текста и строку не раздвигает.
    let height = if text.is_some() { HEIGHT } else { 20.0 };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(BOX + words.x, words.y.max(height)), Sense::click());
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

/// Выключатель строки: включённый белый, как галочка. `label` слышит только экранный диктор.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(38.0, 22.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let lit = response.hovered() || response.has_focus();
    let (fill, knob) = if *on { (Color32::WHITE, Theme::dark().on_accent) } else { (style::INPUT_BG, style::TEXT_MUTED) };
    let border = if *on { Color32::WHITE } else if lit { style::TEXT_MUTED } else { style::TEXT_DIM };
    ui.painter().rect(rect, 11.0, fill, Stroke::new(1.0, border), StrokeKind::Inside);
    let x = if *on { rect.right() - 11.0 } else { rect.left() + 11.0 };
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 7.0, knob);
    let (on, label) = (*on, label.to_owned());
    response.widget_info(move || egui::WidgetInfo::selected(egui::WidgetType::CheckBox, true, on, &label));
    hand(response)
}

/// Переключатель списка: выбранный отмечен фоном и рамкой.
pub fn tab(ui: &mut Ui, label: &str, picked: bool) -> bool {
    let button = face(None, RichText::new(label).font(style::medium(14.0))).selected(picked).frame_when_inactive(picked);
    hand(ui.add(button.min_size(Vec2::new(0.0, HEIGHT)))).clicked()
}

/// Выбор одного из нескольких.
pub fn radio(ui: &mut Ui, on: bool, text: impl Into<WidgetText>) -> bool {
    mark(ui, on, text.into(), true).clicked()
}

/// Поле в одну строку.
pub fn field(text: &mut dyn TextBuffer) -> TextEdit<'_> {
    TextEdit::singleline(text)
        .font(style::regular(14.0))
        .text_color(style::TEXT)
        .margin(FIELD)
        .vertical_align(egui::Align::Center)
        .min_size(Vec2::new(0.0, HEIGHT))
        .desired_width(f32::INFINITY)
}

/// Поле для длинного текста.
pub fn area(text: &mut dyn TextBuffer) -> TextEdit<'_> {
    TextEdit::multiline(text).font(style::regular(14.0)).text_color(style::TEXT).margin(FIELD).desired_width(f32::INFINITY)
}

/// Текст, который правят на месте: рамки у него нет.
pub fn bare(text: &mut dyn TextBuffer) -> TextEdit<'_> {
    TextEdit::singleline(text).font(style::regular(14.0)).text_color(style::TEXT).frame(Frame::NONE).margin(Margin::ZERO).desired_width(f32::INFINITY)
}

pub fn bare_area(text: &mut dyn TextBuffer) -> TextEdit<'_> {
    TextEdit::multiline(text).font(style::regular(14.0)).text_color(style::TEXT).frame(Frame::NONE).margin(Margin::ZERO).desired_width(f32::INFINITY)
}

/// Поиск: лупа внутри поля слева.
pub fn search(ui: &mut Ui, text: &mut dyn TextBuffer, hint: &str) -> Response {
    let width = ui.available_width();
    let margin = Margin { left: 34, ..FIELD };
    let response = ui.add_sized(Vec2::new(width, HEIGHT), field(text).margin(margin).hint_text(hint));
    let place = Rect::from_center_size(egui::pos2(response.rect.left() + 18.0, response.rect.center().y), Vec2::splat(ICON));
    paint_lucide_image(ui, place, Lucide::Search, style::TEXT_DIM);
    response
}

/// Ползунок процента.
pub fn slider(ui: &mut Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>) -> Response {
    ui.spacing_mut().slider_width = ui.available_width();
    ui.add(egui::Slider::new(value, range).show_value(false).step_by(1.0))
}

/// Плитка выбора: иконка и название.
pub fn tile(ui: &mut Ui, icon: Lucide, label: &str, picked: bool, size: Vec2) -> Response {
    let button = face(Some(icon), RichText::new(label).font(style::regular(14.0))).selected(picked).right_text(egui::Atoms::default());
    let tight = |style: &mut egui::Style| style.spacing.button_padding.x = 10.0;
    hand(styled(ui, tight, |ui| ui.add_sized(size, button.truncate())))
}

/// День календаря: рамка появляется только под указателем.
pub fn day(ui: &mut Ui, text: &str, picked: bool, size: Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let theme = Theme::dark();
    let fill = if picked { theme.accent } else if response.hovered() || response.has_focus() { theme.hover_bg } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    let ink = if picked { theme.on_accent } else { style::TEXT };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, style::regular(14.0), ink);
    hand(response)
}

/// Строка-выбор во всю ширину: иконка, название с пояснением и значение справа.
pub fn line(ui: &mut Ui, icon: Lucide, title: &str, sub: &str, value: &str, picked: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::click());
    let (fill, border) = match (picked, response.hovered() || response.has_focus()) {
        (true, _) => (PICKED, style::BORDER_FOCUS),
        (false, true) => (style::HOVER_BG, style::BORDER_HOVER),
        (false, false) => (style::INPUT_BG, style::BORDER),
    };
    ui.painter().rect(rect, CornerRadius::same(4), fill, Stroke::new(1.0, border), StrokeKind::Inside);
    let place = Rect::from_center_size(rect.left_center() + Vec2::new(20.0, 0.0), Vec2::splat(ICON));
    paint_lucide_image(ui, place, icon, if picked { style::TEXT } else { style::TEXT_MUTED });
    let one_line = |text: &str, font: egui::FontId, color: Color32, width: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.replace('\n', " "), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
        ui.painter().layout_job(job)
    };
    let number = one_line(value, style::semibold(14.0), style::TEXT, rect.width() * 0.4);
    let room = rect.width() - number.size().x - 64.0;
    ui.painter().galley(rect.right_center() - Vec2::new(number.size().x + 12.0, number.size().y / 2.0), number, style::TEXT);
    ui.painter().galley(rect.min + Vec2::new(40.0, 8.0), one_line(title, style::regular(14.0), style::TEXT, room), style::TEXT);
    ui.painter().galley(rect.min + Vec2::new(40.0, 28.0), one_line(sub, style::regular(12.0), style::TEXT_MUTED, room), style::TEXT);
    let label = format!("{title}, {value}");
    response.widget_info(move || egui::WidgetInfo::selected(egui::WidgetType::Button, true, picked, &label));
    hand(response)
}

/// Шапка окна: название, пояснение и крестик. `true` — окно закрывают.
pub fn head(ui: &mut Ui, title: &str, sub: &str, icon: Option<Lucide>) -> bool {
    let margin = Margin { left: 24, top: 16, right: 16, bottom: 12 };
    let top = Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            let room = (ui.available_width() - HEIGHT - GAP).max(0.0);
            ui.vertical(|ui| {
                ui.set_width(room);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(title).font(style::semibold(16.0)).color(style::TEXT)).truncate());
                if !sub.is_empty() {
                    ui.horizontal(|ui| {
                        if let Some(icon) = icon {
                            let (place, _) = ui.allocate_exact_size(Vec2::splat(ICON), Sense::hover());
                            paint_lucide_image(ui, place, icon, style::TEXT_MUTED);
                        }
                        ui.add(Label::new(RichText::new(sub).font(style::regular(12.0)).color(style::TEXT_MUTED)).truncate());
                    });
                }
            });
            self::icon(ui, Lucide::X, "Закрыть").clicked()
        })
        .inner
    });
    top.inner
}

/// Низ окна: главная кнопка справа.
pub fn foot(ui: &mut Ui, label: &str) -> bool {
    let margin = Margin { left: 24, top: 0, right: 24, bottom: 24 };
    Frame::new()
        .inner_margin(margin)
        .show(ui, |ui| {
            let size = Vec2::new(ui.available_width(), HEIGHT);
            ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| main_button(ui, label, true)).inner
        })
        .inner
}

/// Настройка: слева название с пояснением, справа выбор или кнопки.
pub fn setting<R>(ui: &mut Ui, title: &str, about: &str, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let size = Vec2::new(ui.available_width(), HEIGHT);
    ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let result = add(ui);
        ui.add_space(GAP);
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(Label::new(RichText::new(title).font(style::semibold(14.0)).color(style::TEXT)).wrap());
            if !about.is_empty() {
                ui.add(Label::new(RichText::new(about).font(style::regular(12.0)).color(style::TEXT_MUTED)).wrap());
            }
        });
        result
    })
}

/// Черта между разделами одного экрана.
pub fn divide(ui: &mut Ui) {
    ui.add_space(16.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, style::SECTION_BORDER));
    ui.add_space(16.0);
}

/// Пустой экран: что это и что сделать. `true` — нажата кнопка.
pub fn empty(ui: &mut Ui, icon: Lucide, title: &str, about: &str, action: Option<&str>) -> bool {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let (place, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        paint_lucide_image(ui, place, icon, style::TEXT_DIM);
        ui.label(RichText::new(title).font(style::semibold(14.0)).color(style::TEXT));
        if !about.is_empty() {
            ui.label(RichText::new(about).font(style::regular(14.0)).color(style::TEXT_MUTED));
        }
        action.is_some_and(|label| plain_button(ui, label))
    })
    .inner
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Элементы egui, у которых есть замена в этом наборе.
    const RAW: [&str; 28] = [
        "Button::new(", "Button::selectable(", "Button::image", "ImageButton", "MenuButton::", ".button(", ".small_button(", ".menu_button(",
        "SubMenuButton", ".selectable_label(", ".selectable_value(", ".toggle_value(", "Checkbox::", ".checkbox(", "RadioButton::", ".radio(",
        ".radio_value(", "ComboBox::", "TextEdit::singleline(", "TextEdit::multiline(", "text_edit_singleline(", "text_edit_multiline(", "Slider::", "DragValue::", "CollapsingHeader::",
        ".collapsing(", "ui.link(", "hyperlink",
    ];

    fn check(folder: &Path, found: &mut Vec<String>) {
        for item in std::fs::read_dir(folder).unwrap().flatten() {
            let path = item.path();
            if path.is_dir() {
                check(&path, found);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                let own = folder.ends_with("app") && ["controls.rs", "design.rs"].iter().any(|name| path.ends_with(name));
                let text = if own { String::new() } else { std::fs::read_to_string(&path).unwrap() };
                for (index, line) in text.lines().enumerate() {
                    let code = line.split("//").next().unwrap_or_default();
                    if let Some(raw) = RAW.iter().find(|raw| code.contains(**raw)) {
                        found.push(format!("{}:{}: {raw}", path.display(), index + 1));
                    }
                }
            }
        }
    }

    #[test]
    fn every_control_comes_from_this_set() {
        let mut found = Vec::new();
        check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../canvas/src/paint"), &mut found);
        assert!(found.is_empty(), "Возьмите элемент из controls.rs:\n{}", found.join("\n"));
    }
}

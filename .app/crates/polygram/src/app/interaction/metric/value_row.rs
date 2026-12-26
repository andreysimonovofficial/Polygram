//! Строка значения в окне «Отметить как результат».

use chrono::{NaiveDate, NaiveDateTime};
use egui::{
    pos2, Align, Color32, Context, CornerRadius, FontFamily, FontId, Frame, Layout, PointerButton,
    Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use egui_lucide::Lucide;
use polygram_canvas::modal::{
    MODAL_BORDER, MODAL_INPUT_BG, MODAL_INPUT_HOVER_BG, MODAL_INPUT_HOVER_BORDER, MODAL_TEXT,
    MODAL_TEXT_MUTED, MODAL_TYPE_ACTIVE_BG, MODAL_TYPE_HOVER_BG,
};
use polygram_canvas::paint_lucide;
use polygram_core::MetricKind;

use super::{is_date_kind, metric_kind_icon, moment::Moment};

/// Фон внутренней рамки тела окна: #222222.
const BG_VALUE_ROW: Color32 = Color32::from_rgb(0x22, 0x22, 0x22);
/// Фон кнопки синхронизации календаря: #2B2B2B.
const BG_SYNC_BASE: Color32 = Color32::from_rgb(0x2B, 0x2B, 0x2B);
/// Фон кнопки синхронизации при наведении: #323232.
const BG_SYNC_HOVER: Color32 = Color32::from_rgb(0x32, 0x32, 0x32);
/// Фон кнопки синхронизации при нажатии: #383838.
const BG_SYNC_ACTIVE: Color32 = Color32::from_rgb(0x38, 0x38, 0x38);

/// Строка существующего Показателя: тип, имя и единица показаны, вводится только значение.
/// У дат рядом с полем есть календарь. Возвращает поле значения.
pub fn render_value_row(
    ui: &mut Ui,
    kind: MetricKind,
    title: &str,
    value: &mut String,
    hint: &str,
    unit: &str,
) -> egui::Response {
    let (frame, _) = ui.allocate_exact_size(Vec2::new(498.0, 52.0), Sense::hover());
    bordered(ui, frame, 4, BG_VALUE_ROW);
    let row = frame.shrink2(Vec2::new(8.0, 9.0));
    let cell = |left: f32, width: f32| {
        Rect::from_min_size(pos2(row.min.x + left, row.min.y), Vec2::new(width, row.height()))
    };

    let type_rect = cell(0.0, 34.0);
    bordered(ui, type_rect, 4, MODAL_INPUT_BG);
    paint_lucide(
        ui,
        Rect::from_center_size(type_rect.center(), Vec2::splat(16.0)),
        metric_kind_icon(kind),
        MODAL_TEXT,
    );
    fixed_text(ui, cell(42.0, 206.0), title, MODAL_TEXT, false);

    let calendar_width = if is_date_kind(kind) { 34.0 } else { 0.0 };
    let field = text_field(
        ui,
        cell(256.0, 130.0 - calendar_width),
        value,
        hint,
        true,
        8.0,
        8.0,
        7.5,
        7.5,
    );
    if is_date_kind(kind) {
        calendar_button(ui, cell(256.0 + 130.0 - calendar_width, calendar_width), value);
    }
    fixed_text(ui, cell(394.0, 88.0), unit, MODAL_TEXT_MUTED, true);
    field
}

fn read(text: &str) -> Moment {
    let text = text.trim();
    let full = NaiveDateTime::parse_from_str(text, "%d.%m.%Y %H:%M").ok();
    let date = full.map(|moment| moment.date()).or_else(|| NaiveDate::parse_from_str(text, "%d.%m.%Y").ok());
    Moment::new(date, full.map(|moment| moment.time()))
}

fn write(moment: &Moment) -> String {
    match (moment.date, moment.time) {
        (Some(date), Some(time)) => date.and_time(time).format("%d.%m.%Y %H:%M").to_string(),
        (Some(date), None) => date.format("%d.%m.%Y").to_string(),
        _ => String::new(),
    }
}

/// Кнопка календаря: выбранная дата записывается в поле, поэтому её можно стереть.
fn calendar_button(ui: &mut Ui, rect: Rect, value: &mut String) {
    let response = ui.interact(rect, ui.auto_id_with("calendar"), Sense::click());
    let fill = if response.is_pointer_button_down_on() {
        BG_SYNC_ACTIVE
    } else if response.hovered() {
        BG_SYNC_HOVER
    } else {
        BG_SYNC_BASE
    };
    bordered(ui, rect, 2, fill);
    paint_lucide(
        ui,
        Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
        metric_kind_icon(MetricKind::Date),
        MODAL_TEXT_MUTED,
    );
    egui::Popup::from_toggle_button_response(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let id = ui.id().with("moment");
            let shown = ui.data(|data| data.get_temp::<(String, Moment)>(id));
            let mut moment = match shown {
                Some((text, moment)) if text == *value => moment,
                _ => read(value),
            };
            let before = moment.value();
            ui.set_width(460.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            moment.ui(ui, true);
            if moment.value() != before || value.trim().is_empty() && moment.value().is_some() {
                *value = write(&moment);
            }
            ui.data_mut(|data| data.insert_temp(id, (value.clone(), moment)));
        });
}

fn bordered(ui: &Ui, rect: Rect, radius: u8, fill: Color32) {
    ui.painter().rect(
        rect,
        CornerRadius::same(radius),
        fill,
        Stroke::new(1.0, MODAL_BORDER),
        StrokeKind::Middle,
    );
}

/// Нередактируемая ячейка: длинный текст сокращается, целиком он виден в подсказке.
fn fixed_text(ui: &mut Ui, rect: Rect, text: &str, color: Color32, right_align: bool) {
    bordered(ui, rect, 2, MODAL_INPUT_BG);
    let layout = if right_align {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let inner = rect.shrink2(Vec2::new(10.0, 0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
    child.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(FontId::new(14.0, FontFamily::Name("inter_medium".into())))
                .color(color),
        )
        .truncate()
        .selectable(false),
    );
}

/// Текстовое поле модального окна в заданном прямоугольнике.
fn text_field(
    ui: &mut Ui,
    rect: Rect,
    text: &mut String,
    hint: &str,
    right_align: bool,
    pad_l: f32,
    pad_r: f32,
    pad_t: f32,
    pad_b: f32,
) -> egui::Response {
    let hovered = ui
        .ctx()
        .input(|input| input.pointer.hover_pos())
        .map_or(false, |position| rect.contains(position));
    let fill = if hovered {
        MODAL_INPUT_HOVER_BG
    } else {
        MODAL_INPUT_BG
    };
    let stroke = if hovered {
        MODAL_INPUT_HOVER_BORDER
    } else {
        MODAL_BORDER
    };
    ui.painter().rect_filled(rect, CornerRadius::same(2), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, stroke),
        StrokeKind::Middle,
    );

    let inner = Rect::from_min_max(
        pos2(rect.min.x + pad_l, rect.min.y + pad_t),
        pos2(rect.max.x - pad_r, rect.max.y - pad_b),
    );
    let layout = if right_align {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
    child.add(
        egui::TextEdit::singleline(text)
            .font(FontId::new(14.0, FontFamily::Name("inter_medium".into())))
            .frame(
                Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::new(0.0, Color32::TRANSPARENT)),
            )
            .text_color(MODAL_TEXT)
            .hint_text(hint),
    )
}

/// Окрасить текст строкой, прижатой к правому краю прямоугольника.
fn paint_right_aligned(ui: &Ui, rect: Rect, text: &str, pad_right: f32) {
    let font_id = FontId::new(14.0, FontFamily::Name("inter_medium".into()));
    let galley = ui.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_owned(), font_id, MODAL_TEXT));
    let x = rect.max.x - pad_right - galley.size().x;
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(x, y), galley, MODAL_TEXT);
}

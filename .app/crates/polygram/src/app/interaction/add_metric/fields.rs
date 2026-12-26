//! Общая горизонтальная форма добавления и изменения Показателя.

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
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

use super::{is_date_kind, metric_kind_icon, metric_kind_next, render_date_time_popup};

/// Фон внутренней рамки тела окна: #222222.
const BG_VALUE_ROW: Color32 = Color32::from_rgb(0x22, 0x22, 0x22);
/// Фон кнопки синхронизации календаря: #2B2B2B.
const BG_SYNC_BASE: Color32 = Color32::from_rgb(0x2B, 0x2B, 0x2B);
/// Фон кнопки синхронизации при наведении: #323232.
const BG_SYNC_HOVER: Color32 = Color32::from_rgb(0x32, 0x32, 0x32);
/// Фон кнопки синхронизации при нажатии: #383838.
const BG_SYNC_ACTIVE: Color32 = Color32::from_rgb(0x38, 0x38, 0x38);

/// Мутабельные поля одной формы Показателя без привязки к конкретному окну.
pub struct MetricForm<'a> {
    pub kind: &'a mut MetricKind,
    pub name: &'a mut String,
    pub description: &'a mut String,
    pub value: &'a mut String,
    pub unit: &'a mut String,
    pub date: &'a mut Option<NaiveDate>,
    pub date_popup_open: &'a mut bool,
    pub time: &'a mut Option<NaiveTime>,
}

/// Нарисовать фирменную горизонтальную строку полей Показателя.
///
/// `allow_type_change` отключает смену типа существующей записи, сохраняя её
/// доменное определение. `source_clicked` открывает сценарий источника окна.
pub fn render_metric_form(
    ui: &mut Ui,
    ctx: &Context,
    form: MetricForm<'_>,
    allow_type_change: bool,
    mut source_clicked: impl FnMut(),
) {
    Frame::new()
        .fill(Color32::from_rgb(0x1E, 0x1E, 0x1E))
        .inner_margin(egui::Margin {
            left: 20,
            top: 4,
            right: 20,
            bottom: 16,
        })
        .show(ui, |ui| {
            let frame_size = Vec2::new(498.0, 52.0);
            let (frame_rect, _) = ui.allocate_exact_size(frame_size, Sense::hover());
            ui.painter()
                .rect_filled(frame_rect, CornerRadius::same(4), BG_VALUE_ROW);
            ui.painter().rect_stroke(
                frame_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, MODAL_BORDER),
                StrokeKind::Middle,
            );

            const PAD: f32 = 8.0;
            let work = Rect::from_min_max(
                pos2(frame_rect.min.x + PAD, frame_rect.min.y + PAD),
                pos2(frame_rect.max.x - PAD, frame_rect.max.y - PAD),
            );
            const ELEM_H: f32 = 34.0;
            let elem_y = work.min.y + (work.height() - ELEM_H) / 2.0;
            let mut x = work.min.x;

            // Иконка типа: при добавлении переключает тип, при изменении показывает текущий.
            let type_rect = Rect::from_min_size(pos2(x, elem_y), Vec2::splat(34.0));
            let type_sense = if allow_type_change {
                Sense::click()
            } else {
                Sense::hover()
            };
            let type_response = ui.interact(type_rect, ui.auto_id_with("type_button"), type_sense);
            let hovered = type_response.hovered();
            let pressed = allow_type_change
                && hovered
                && ui
                    .ctx()
                    .input(|input| input.pointer.button_down(PointerButton::Primary));
            let fill = if pressed {
                MODAL_TYPE_ACTIVE_BG
            } else if hovered {
                MODAL_TYPE_HOVER_BG
            } else {
                MODAL_INPUT_BG
            };
            ui.painter()
                .rect_filled(type_rect, CornerRadius::same(4), fill);
            ui.painter().rect_stroke(
                type_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, MODAL_BORDER),
                StrokeKind::Middle,
            );
            let icon_rect = Rect::from_center_size(type_rect.center(), Vec2::splat(16.0));
            paint_lucide(ui, icon_rect, metric_kind_icon(*form.kind), MODAL_TEXT);
            if allow_type_change && type_response.clicked() {
                *form.kind = metric_kind_next(*form.kind);
                form.value.clear();
                *form.date = None;
                *form.date_popup_open = false;
                *form.time = None;
            }
            x += 34.0 + 8.0;

            // Название занимает оставшуюся свободную ширину.
            let name_w = work.width() - 34.0 - 130.0 - 88.0 - 3.0 * 8.0;
            let name_rect = Rect::from_min_size(pos2(x, elem_y), Vec2::new(name_w, ELEM_H));
            text_field(
                ui,
                name_rect,
                &mut *form.name,
                "Имя Показателя",
                false,
                10.0,
                10.0,
                7.5,
                7.5,
            );
            x += name_w + 8.0;

            // Значение и кнопка источника образуют один визуальный блок.
            let comp_rect = Rect::from_min_size(pos2(x, elem_y), Vec2::new(130.0, ELEM_H));
            ui.painter()
                .rect_filled(comp_rect, CornerRadius::same(2), MODAL_INPUT_BG);
            ui.painter().rect_stroke(
                comp_rect,
                CornerRadius::same(2),
                Stroke::new(1.0, MODAL_BORDER),
                StrokeKind::Middle,
            );
            let inner = Rect::from_min_max(
                pos2(comp_rect.min.x + 1.0, comp_rect.min.y + 1.0),
                pos2(comp_rect.max.x - 1.0, comp_rect.max.y - 1.0),
            );
            const VALUE_W: f32 = 96.0;

            if is_date_kind(*form.kind) {
                let date_rect = Rect::from_min_size(
                    pos2(inner.min.x, inner.min.y),
                    Vec2::new(VALUE_W, inner.height()),
                );
                let date_response =
                    ui.interact(date_rect, ui.auto_id_with("date_button"), Sense::click());
                let hovered = date_response.hovered();
                let pressed = hovered
                    && ui
                        .ctx()
                        .input(|input| input.pointer.button_down(PointerButton::Primary));
                let fill = if pressed || hovered {
                    MODAL_INPUT_HOVER_BG
                } else {
                    MODAL_INPUT_BG
                };
                let stroke = if hovered || pressed {
                    MODAL_INPUT_HOVER_BORDER
                } else {
                    MODAL_BORDER
                };
                ui.painter()
                    .rect_filled(date_rect, CornerRadius::same(2), fill);
                ui.painter().rect_stroke(
                    date_rect,
                    CornerRadius::same(2),
                    Stroke::new(1.0, stroke),
                    StrokeKind::Middle,
                );
                if date_response.clicked() {
                    *form.date_popup_open = true;
                }
                if *form.date_popup_open {
                    let mut picked = false;
                    egui::Window::new("Выберите дату")
                        .collapsible(false)
                        .resizable(false)
                        .show(ctx, |ui| {
                            if render_date_time_popup(ui, &mut *form.date, &mut *form.time) {
                                picked = true;
                            }
                        });
                    if picked {
                        *form.date_popup_open = false;
                    }
                }
                *form.value = match (*form.date, *form.time) {
                    (Some(date), Some(time)) => {
                        date.and_time(time).format("%d.%m.%Y %H:%M").to_string()
                    }
                    (Some(date), None) => date.format("%d.%m.%Y").to_string(),
                    _ => String::new(),
                };
                let date_label = match (*form.date, *form.time) {
                    (Some(date), Some(time)) => {
                        date.format("%d.%m.%Y").to_string()
                            + " "
                            + &time.format("%H:%M").to_string()
                    }
                    (Some(date), None) => date.format("%d.%m.%Y").to_string(),
                    (None, Some(time)) => "дата ".to_owned() + &time.format("%H:%M").to_string(),
                    _ => "дата".to_string(),
                };
                paint_right_aligned(ui, date_rect, &date_label, 8.0);
            } else {
                let value_text_rect = Rect::from_min_max(
                    pos2(inner.min.x + 8.0, inner.min.y + 7.5),
                    pos2(inner.min.x + VALUE_W - 8.0, inner.max.y - 7.5),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(value_text_rect)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                child.add(
                    egui::TextEdit::singleline(&mut *form.value)
                        .font(FontId::new(14.0, FontFamily::Name("inter_medium".into())))
                        .frame(
                            Frame::new()
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::new(0.0, Color32::TRANSPARENT)),
                        )
                        .text_color(MODAL_TEXT)
                        .hint_text("Значение"),
                );
            }

            let divider_x = inner.min.x + VALUE_W;
            ui.painter().line_segment(
                [pos2(divider_x, inner.min.y), pos2(divider_x, inner.max.y)],
                Stroke::new(1.0, MODAL_BORDER),
            );

            const SYNC_W: f32 = 32.0;
            let sync_rect = Rect::from_min_size(
                pos2(inner.min.x + VALUE_W, inner.min.y),
                Vec2::new(SYNC_W, inner.height()),
            );
            let sync_response =
                ui.interact(sync_rect, ui.auto_id_with("sync_button"), Sense::click());
            let hovered = sync_response.hovered();
            let pressed = hovered
                && ui
                    .ctx()
                    .input(|input| input.pointer.button_down(PointerButton::Primary));
            let fill = if pressed {
                BG_SYNC_ACTIVE
            } else if hovered {
                BG_SYNC_HOVER
            } else {
                BG_SYNC_BASE
            };
            let sync_fill_rect = Rect::from_min_size(
                pos2(sync_rect.min.x + 1.0, sync_rect.min.y),
                Vec2::new(SYNC_W - 1.0, sync_rect.height()),
            );
            ui.painter()
                .rect_filled(sync_fill_rect, CornerRadius::same(0), fill);
            let icon_rect = Rect::from_center_size(sync_rect.center(), Vec2::splat(15.0));
            paint_lucide(ui, icon_rect, Lucide::CalendarSync, MODAL_TEXT_MUTED);
            if sync_response.clicked() {
                source_clicked();
            }
            x += 130.0 + 8.0;

            let unit_rect = Rect::from_min_size(pos2(x, elem_y), Vec2::new(88.0, ELEM_H));
            text_field(
                ui,
                unit_rect,
                &mut *form.unit,
                "Ед.",
                true,
                10.0,
                10.0,
                8.0,
                8.0,
            );

            let description_rect = Rect::from_min_size(
                pos2(frame_rect.min.x, frame_rect.max.y + 8.0),
                Vec2::new(frame_rect.width(), 64.0),
            );
            ui.painter()
                .rect_filled(description_rect, CornerRadius::same(4), MODAL_INPUT_BG);
            ui.painter().rect_stroke(
                description_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, MODAL_BORDER),
                StrokeKind::Middle,
            );
            ui.put(
                description_rect.shrink2(Vec2::splat(8.0)),
                egui::TextEdit::multiline(&mut *form.description)
                    .frame(Frame::NONE)
                    .font(FontId::new(13.0, FontFamily::Name("inter_medium".into())))
                    .text_color(MODAL_TEXT)
                    .hint_text("Описание показателя"),
            );
        });
}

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
            let text = value.trim();
            let full = NaiveDateTime::parse_from_str(text, "%d.%m.%Y %H:%M").ok();
            let before = (
                full.map(|moment| moment.date())
                    .or_else(|| NaiveDate::parse_from_str(text, "%d.%m.%Y").ok()),
                full.map(|moment| moment.time()),
            );
            let (mut date, mut time) = before;
            let picked = render_date_time_popup(ui, &mut date, &mut time);
            if (date, time) != before {
                if let Some(date) = date {
                    *value = match time {
                        Some(time) => date.and_time(time).format("%d.%m.%Y %H:%M").to_string(),
                        None => date.format("%d.%m.%Y").to_string(),
                    };
                }
            }
            if picked {
                ui.close();
            }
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

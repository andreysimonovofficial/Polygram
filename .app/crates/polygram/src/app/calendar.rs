//! Месяц календаря: один вид для времени показателя, даты в заметке и отбора по датам.

use chrono::{Datelike, Days, Months, NaiveDate};
use egui::{vec2, Align2, Color32, CornerRadius, Rect, Sense, Ui};
use egui_lucide::Lucide;

use super::{controls, sidebar::style};

const MONTH_TITLES: [&str; 12] = [
    "Январь",
    "Февраль",
    "Март",
    "Апрель",
    "Май",
    "Июнь",
    "Июль",
    "Август",
    "Сентябрь",
    "Октябрь",
    "Ноябрь",
    "Декабрь",
];
pub const DAYS: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
const GAP: f32 = 4.0;

/// Рисует месяц и возвращает нажатый день. `month` помнит, какой месяц открыт; `chosen` — выбранные дни, первый и последний.
pub fn month(
    ui: &mut Ui,
    month: &mut Option<NaiveDate>,
    chosen: Option<(NaiveDate, NaiveDate)>,
    today: NaiveDate,
) -> Option<NaiveDate> {
    let side = ((ui.available_width() - GAP * 6.0) / 7.0).clamp(28.0, 38.0);
    let cell = vec2(side, controls::HEIGHT);
    let first = month
        .unwrap_or_else(|| chosen.map_or(today, |(from, _)| from))
        .with_day(1)
        .unwrap_or(today);
    let mut pressed = None;
    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
    ui.horizontal(|ui| {
        let title = format!("{} {}", MONTH_TITLES[first.month0() as usize], first.year());
        let (rect, _) = ui.allocate_exact_size(
            vec2(cell.x * 7.0 + GAP * 5.0 - 2.0 * 32.0, 32.0),
            Sense::hover(),
        );
        ui.painter().text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            title,
            style::semibold(14.0),
            Color32::WHITE,
        );
        if controls::icon(ui, Lucide::ChevronLeft, "Предыдущий месяц").clicked() {
            *month = first.checked_sub_months(Months::new(1));
        }
        if controls::icon(ui, Lucide::ChevronRight, "Следующий месяц").clicked() {
            *month = first.checked_add_months(Months::new(1));
        }
    });
    ui.horizontal(|ui| {
        for day in DAYS {
            let (rect, _) = ui.allocate_exact_size(vec2(cell.x, 20.0), Sense::hover());
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                day,
                style::regular(12.0),
                style::TEXT_MUTED,
            );
        }
    });
    let shift = first.weekday().num_days_from_monday() as usize;
    let days = first
        .checked_add_months(Months::new(1))
        .map_or(31, |next| (next - first).num_days()) as usize;
    // Шесть недель всегда: окно не прыгает при листании.
    for week in 0..6_usize {
        ui.horizontal(|ui| {
            for column in 0..7 {
                let Some(day) = (week * 7 + column + 1)
                    .checked_sub(shift)
                    .filter(|day| (1..=days).contains(day))
                else {
                    ui.allocate_exact_size(cell, Sense::hover());
                    continue;
                };
                let date = first + Days::new(day as u64 - 1);
                let edge = chosen.is_some_and(|(from, to)| date == from || date == to);
                if chosen.is_some_and(|(from, to)| from < date && date < to) {
                    ui.painter().rect_filled(
                        Rect::from_min_size(ui.cursor().min, cell),
                        CornerRadius::same(4),
                        style::BORDER,
                    );
                }
                let button = controls::day(ui, &day.to_string(), edge, cell);
                button.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::Button,
                        true,
                        edge,
                        date.format("%d.%m.%Y").to_string(),
                    )
                });
                if date == today && !edge {
                    ui.painter().circle_filled(
                        button.rect.center_bottom() - vec2(0.0, 5.0),
                        1.5,
                        Color32::WHITE,
                    );
                }
                if button.clicked() {
                    pressed = Some(date);
                }
            }
        });
    }
    pressed
}

/// Выбор одного дня или нескольких подряд.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub first: Option<NaiveDate>,
    pub month: Option<NaiveDate>,
}

impl Span {
    /// Возвращает выбранные дни и признак, что выбор закончен: второй раз нажали тот же день или последний.
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        chosen: Option<(NaiveDate, NaiveDate)>,
        today: NaiveDate,
    ) -> Option<((NaiveDate, NaiveDate), bool)> {
        let day = month(ui, &mut self.month, chosen, today);
        let hint = if self.first.is_some() {
            "Теперь последний день или тот же ещё раз"
        } else {
            "Один день: нажмите дважды. Несколько: первый и последний"
        };
        ui.add(
            egui::Label::new(
                egui::RichText::new(hint)
                    .font(style::regular(12.0))
                    .color(style::TEXT_MUTED),
            )
            .wrap(),
        );
        Some(self.press(day?))
    }

    fn press(&mut self, day: NaiveDate) -> ((NaiveDate, NaiveDate), bool) {
        match self.first.take() {
            Some(first) => ((first.min(day), first.max(day)), true),
            None => {
                self.first = Some(day);
                ((day, day), false)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_presses_choose_a_day_or_several() {
        let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let mut span = Span::default();
        assert_eq!(span.press(day(30)), ((day(30), day(30)), false));
        assert_eq!(
            span.press(day(28)),
            ((day(28), day(30)), true),
            "порядок нажатий не важен"
        );
        span.press(day(5));
        assert_eq!(span.press(day(5)), ((day(5), day(5)), true));
    }
}

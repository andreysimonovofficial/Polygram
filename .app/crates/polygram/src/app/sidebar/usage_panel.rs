//! Расход открытой сессии: число в строке сессии и подробный счёт по нажатию.

use chrono::TimeZone;
use egui::{Align, Color32, FontId, Frame, Layout, Margin, Rect, RichText, Sense, Ui, Vec2};

use super::{sessions::ChatSession, style};
use crate::app::claude::PlanLimit;
use crate::app::controls::plain_button;
use crate::app::spending::{dollars, Day};
use crate::app::usage::{short, SessionUsage, Usage};

/// Меньше этого до предела — в строке вместо цены стоит остаток.
const NEAR: u64 = 1_000_000;
const WIDTH: f32 = 400.0;

/// Что известно о расходе прямо сейчас.
#[derive(Default)]
pub struct Meter {
    /// Ещё не законченный ответ.
    pub live: Usage,
    /// Сколько узел может потратить до самого тесного предела.
    pub left: Option<u64>,
    pub day: Day,
    pub plan_limit: Option<PlanLimit>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Press {
    Limit,
    NewSession,
}

fn price(usage: &SessionUsage, meter: &Meter) -> Option<String> {
    if let Some(limit) = meter.plan_limit.filter(|_| usage.plan) {
        return Some(format!("подписка {}%", limit.percent));
    }
    if usage.plan || usage.total.cost == 0 {
        return None;
    }
    match meter.left {
        Some(left) if left <= NEAR => Some(format!("осталось {}", dollars(left))),
        _ => Some(format!(
            "{}{}",
            about(usage, meter),
            dollars(usage.total.cost)
        )),
    }
}

fn about(usage: &SessionUsage, meter: &Meter) -> &'static str {
    if usage.about || meter.live.tokens() > 0 {
        "≈ "
    } else {
        ""
    }
}

fn tokens(usage: &SessionUsage, meter: &Meter) -> u64 {
    usage.total.tokens().saturating_add(meter.live.tokens())
}

/// Подпись для строки сессии: сначала полная, затем короче, чтобы поместилась в узкий чат.
fn figures(session: &ChatSession, meter: &Meter) -> Vec<String> {
    let empty = SessionUsage::default();
    let usage = session.usage.as_ref().unwrap_or(&empty);
    let all = tokens(usage, meter);
    if all == 0 {
        return Vec::new();
    }
    let short = format!("{}{}", about(usage, meter), short(all));
    let mut figures = vec![format!("{short} токенов"), short.clone()];
    if let Some(price) = price(usage, meter) {
        figures.insert(0, format!("{short} · {price}"));
        figures.insert(0, format!("{short} токенов · {price}"));
    }
    figures
}

/// Короткое число для списка сессий.
pub fn in_list(session: &ChatSession) -> String {
    match &session.usage {
        Some(usage) => format!(
            "{}{}",
            if usage.about { "≈ " } else { "" },
            short(usage.total.tokens())
        ),
        None => String::new(),
    }
}

fn width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    })
}

/// Число справа от номера сессии. Рисуется в раскладке справа налево.
pub fn render(ui: &mut Ui, session: &ChatSession, meter: &Meter) -> Option<Press> {
    let near = price(
        session.usage.as_ref().unwrap_or(&SessionUsage::default()),
        meter,
    )
    .is_some_and(|price| !price.ends_with('$') || price.starts_with("осталось"));
    let font = if near {
        style::semibold(12.0)
    } else {
        style::regular(12.0)
    };
    // Номер сессии виден всегда.
    let room = ui.available_width() - 110.0;
    let figure = figures(session, meter)
        .into_iter()
        .find(|text| width(ui, text, &font) + 16.0 <= room)?;
    let size = Vec2::new(width(ui, &figure, &font) + 16.0, ui.available_height());
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Расход сессии"));
    if response.hovered()
        || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response))
    {
        ui.painter().rect_filled(rect, 5.0, style::HOVER_BG);
    }
    let color = if near {
        style::TEXT
    } else {
        style::TEXT_SECONDARY
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        figure,
        font,
        color,
    );
    let mut pressed = None;
    egui::Popup::from_toggle_button_response(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(WIDTH.min(ui.ctx().content_rect().width() - 48.0));
            Frame::new()
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| details(ui, session, meter, &mut pressed));
        });
    if pressed.is_some() {
        egui::Popup::close_all(ui.ctx());
    }
    pressed
}

fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(style::regular(12.0))
                .color(style::TEXT_MUTED),
        )
        .wrap(),
    );
}

fn strong(ui: &mut Ui, text: impl Into<String>) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(style::semibold(14.0))
                .color(style::TEXT),
        )
        .wrap(),
    );
}

fn row(ui: &mut Ui, name: &str, value: String) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(name)
                .font(style::regular(14.0))
                .color(style::TEXT_SECONDARY),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .font(style::semibold(14.0))
                    .color(style::TEXT),
            );
        });
    });
}

fn bar(ui: &mut Ui, part: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, style::BORDER);
    ui.painter().rect_filled(
        Rect::from_min_size(
            rect.min,
            Vec2::new(rect.width() * part.clamp(0.0, 1.0), 6.0),
        ),
        3.0,
        style::TEXT,
    );
}

fn part(ui: &mut Ui) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);
}

fn details(ui: &mut Ui, session: &ChatSession, meter: &Meter, pressed: &mut Option<Press>) {
    let empty = SessionUsage::default();
    let usage = session.usage.as_ref().unwrap_or(&empty);
    let all = tokens(usage, meter);
    if all == 0 {
        strong(ui, "Нет данных о расходе");
        note(ui, "Сессия началась раньше, чем Polygram стал считать токены, или модель не сообщает расход. Новые ответы попадут в счёт.");
        return;
    }
    let about = about(usage, meter);
    let paid = !usage.plan && usage.total.cost > 0;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{about}{}", short(all)))
                .font(style::semibold(26.0))
                .color(style::TEXT),
        );
        ui.label(
            RichText::new("токенов")
                .font(style::regular(14.0))
                .color(style::TEXT_MUTED),
        );
        if paid {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{about}{}", dollars(usage.total.cost)))
                        .font(style::semibold(26.0))
                        .color(style::TEXT),
                );
            });
        }
    });
    if usage.partial {
        note(
            ui,
            "Первые ответы этой сессии в счёт не вошли: тогда Polygram ещё не считал токены.",
        );
    }
    note(
        ui,
        if paid {
            "Цена примерная, точная сумма в счёте Claude."
        } else if usage.plan {
            "Токены это кусочки слов, которыми измеряют работу ИИ."
        } else {
            "Цену этой модели показывает её кабинет: у Gemini это Google AI Studio."
        },
    );
    ui.add_space(8.0);
    let mut sum = usage.total;
    sum.add(meter.live);
    if usage.about {
        row(
            ui,
            "Услышано и прочитано",
            format!("≈ {}", short(sum.read + sum.reread)),
        );
        row(ui, "Сказано", format!("≈ {}", short(sum.written)));
    } else {
        row(ui, "Прочитано впервые", short(sum.read));
        row(ui, "Прочитано повторно", short(sum.reread));
        row(ui, "Написано агентом", short(sum.written));
    }
    if let Some(today) = usage.part_of_today() {
        part(ui);
        let money = if paid {
            format!(" · {}", dollars(today.cost))
        } else {
            String::new()
        };
        row(
            ui,
            "Из них сегодня",
            format!("{}{money}", short(today.tokens())),
        );
        note(ui, "Перед каждым ответом агент перечитывает разговор. Для нового дела дешевле новая сессия.");
        ui.add_space(4.0);
        if plain_button(ui, "Новая сессия") {
            *pressed = Some(Press::NewSession);
        }
    }
    if usage.plan {
        part(ui);
        match meter.plan_limit {
            Some(limit) => {
                strong(
                    ui,
                    format!("Подписка Claude израсходована на {}%", limit.percent),
                );
                bar(ui, f32::from(limit.percent) / 100.0);
                let time = chrono::Local
                    .timestamp_opt(limit.resets, 0)
                    .single()
                    .map(|time| time.format("%d.%m в %H:%M").to_string());
                note(
                    ui,
                    format!(
                        "Предел общий для всех сессий. Обновится {}.",
                        time.unwrap_or_else(|| "позже".to_owned())
                    ),
                );
            }
            None => {
                strong(ui, "Входит в подписку Claude");
                note(ui, "Отдельно платить за эти токены не нужно.");
            }
        }
    } else if paid {
        part(ui);
        let near = meter.left.filter(|left| *left <= NEAR);
        if let Some(left) = near {
            strong(
                ui,
                format!("До предела на сегодня осталось {}", dollars(left)),
            );
        }
        let limit = meter.day.limit;
        row(
            ui,
            "Сегодня во всех сессиях",
            match limit {
                Some(limit) => format!("{} из {}", dollars(meter.day.counted), dollars(limit)),
                None => dollars(meter.day.money()),
            },
        );
        if let Some(limit) = limit.filter(|limit| *limit > 0) {
            bar(ui, (meter.day.counted as f64 / limit as f64) as f32);
        }
        ui.add_space(8.0);
        if plain_button(
            ui,
            if limit.is_some() {
                "Изменить предел"
            } else {
                "Задать предел"
            },
        ) {
            *pressed = Some(Press::Limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sidebar::sessions::SessionInitiator;
    use crate::app::sidebar::state::SidebarState;

    #[test]
    fn line_shows_tokens_and_only_known_money() {
        let mut state = SidebarState::default();
        let id = state.begin_session("205", SessionInitiator::User, "Видео", &[]);
        let mut session = state.session("205", &id).unwrap().clone();
        let mut meter = Meter::default();
        assert!(figures(&session, &meter).is_empty());
        let used = Usage {
            read: 34_000,
            reread: 88_000,
            written: 6_000,
            cost: 400_000,
        };
        session
            .usage
            .get_or_insert_with(Default::default)
            .add(used, false, false);
        assert_eq!(figures(&session, &meter)[0], "128 тыс. токенов · 0,40 $");
        meter.left = Some(900_000);
        assert_eq!(
            figures(&session, &meter)[0],
            "128 тыс. токенов · осталось 0,90 $"
        );
        meter.live = Usage {
            read: 2_000,
            ..Default::default()
        };
        assert!(figures(&session, &meter)[0].starts_with("≈ 130 тыс."));
        meter.live = Usage::default();
        session.usage.as_mut().unwrap().add(used, true, false);
        assert_eq!(figures(&session, &meter)[0], "256 тыс. токенов");
        meter.plan_limit = Some(PlanLimit {
            percent: 82,
            resets: 0,
        });
        assert_eq!(
            figures(&session, &meter)[0],
            "256 тыс. токенов · подписка 82%"
        );
    }
}

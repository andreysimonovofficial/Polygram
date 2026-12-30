//! Рамка вокруг нужной кнопки, затемнение остального и подсказка рядом.

use std::collections::HashSet;

use egui::{
    pos2, Color32, Context, CornerRadius, Frame, Id, LayerId, Margin, Order, PointerButton, Rect,
    RichText, Stroke, StrokeKind, Vec2,
};

use super::steps::{Step, CANVAS, PROCESS_MENU};
use super::{marks, replies, reply, Ask, Place};
use crate::app::controls::{main_button, plain_button};
use crate::app::sidebar::style;
use crate::app::PolygramApp;

const WIDTH: f32 = 360.0;
const GAP: f32 = 14.0;
const CARD_BG: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
const CARD_BORDER: Color32 = Color32::from_rgb(0x5a, 0x5b, 0x5e);
/// Окнам нужно время, чтобы появиться: до этого показ не считается остановленным.
const PATIENCE: f64 = 0.4;

#[derive(Clone, Copy)]
enum Answer {
    Enough,
    Clear,
    Continue,
}

fn card_id() -> Id {
    Id::unique("poly_guide_card")
}

impl PolygramApp {
    /// Esc останавливает показ и больше ничего не закрывает.
    pub(crate) fn guide_keys(&mut self, ctx: &Context) {
        if self.guide.show.is_some()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.stop_show();
        }
    }

    /// Место на карте, где человек нажимает правую кнопку.
    pub(crate) fn mark_map(&self, ui: &egui::Ui) {
        if !matches!(&self.guide.show, Some(show) if show.place == Place::CreateProcess) {
            return;
        }
        let first = self
            .first_department()
            .and_then(|(id, _)| self.canvas.objects.iter().find(|object| object.id == id));
        let rect = first.map_or_else(
            || Rect::from_center_size(ui.clip_rect().center(), Vec2::new(280.0, 180.0)),
            |object| {
                let (x, y) = (object.rect.x as i32, object.rect.y as i32);
                let end = self
                    .canvas
                    .cell_to_screen(x + object.rect.w as i32, y + object.rect.h as i32);
                Rect::from_two_pos(self.canvas.cell_to_screen(x, y), end)
            },
        );
        marks::mark(ui, CANVAS, rect);
    }

    /// Человек сделал то, ради чего был показ.
    fn finish_show(&mut self) -> bool {
        let Some(show) = &self.guide.show else {
            return true;
        };
        match show.place {
            Place::Start if self.poly_thinks() && self.executor_ready() => {
                self.guide.show = None;
                self.close_settings();
                let next = vec![
                    reply("Показать", Ask::Show(Place::CreateProcess)),
                    reply(
                        "Позже",
                        Ask::Nothing("Хорошо, спросите, когда понадобится.".to_owned()),
                    ),
                ];
                self.say(
                    "Готово: Поли и исполнители подключены. Дальше создадим первый процесс?",
                    replies(next),
                );
                true
            }
            Place::CreateProcess => {
                let new = self.canvas.objects.iter().find(|object| {
                    object.kind == polygram_core::NodeKind::Process
                        && !show.objects.contains(&object.id)
                });
                let Some(new) = new else { return false };
                let parent = new
                    .parent
                    .as_ref()
                    .and_then(|id| self.canvas.objects.iter().find(|object| object.id == *id));
                let whereabouts = parent.map_or("на карте".to_owned(), |parent| {
                    format!("в отделе «{}»", parent.name)
                });
                let text = format!("Готово: «{}» стоит {whereabouts}. Имя меняется там же: правая кнопка мыши, «Переименовать».", new.name);
                self.guide.show = None;
                self.say(&text, Vec::new());
                true
            }
            _ => false,
        }
    }

    pub(crate) fn render_guide(&mut self, ctx: &Context) {
        if self.finish_show() {
            marks::want(ctx, None);
            return;
        }
        let Some(show) = &self.guide.show else { return };
        let steps = self.show_steps(show);
        let known = !matches!(&show.place, Place::CreateProcess);
        let names = steps.iter().map(|step| step.mark.clone());
        marks::want(
            ctx,
            Some(
                names
                    .chain(["chat", "close", "window", PROCESS_MENU].map(str::to_owned))
                    .collect::<HashSet<_>>(),
            ),
        );
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        // Вход, установка и страница ключа ведут человека сами.
        if show.place == Place::Start
            && self.settings_window.is_open()
            && (self.accounts.page.is_some() || self.claude.connecting())
        {
            self.guide
                .show
                .iter_mut()
                .for_each(|show| (show.missing, show.missed) = (None, None));
            return;
        }
        let now = ctx.input(|input| input.time);
        let current = steps.iter().enumerate().rev().find_map(|(index, step)| {
            Some((
                index,
                marks::visible(ctx, &step.mark).filter(|_| !step.waits)?,
            ))
        });
        // Нужный раздел уже открыт, а кнопка ещё не появилась: например, проверяется вход.
        let opening = current.is_some_and(|(index, _)| steps[index].mark.starts_with("section:"))
            && show
                .place
                .section()
                .is_some_and(|section| self.settings_window.shows(section));
        let current = current.filter(|_| !opening);
        let modal = ctx.memory(|memory| memory.top_modal_layer()).is_some();
        let Some(show) = &mut self.guide.show else {
            return;
        };
        show.missing = if current.is_some() || opening {
            None
        } else {
            show.missing.or(Some(now))
        };
        let reading = current.is_some_and(|(index, _)| steps[index].reading);
        if let Some((position, button)) = clicked(ctx) {
            let on_card = ctx
                .memory(|memory| memory.area_rect(card_id()))
                .is_some_and(|rect| rect.contains(position));
            let on_target = current.is_some_and(|(_, rect)| rect.expand(6.0).contains(position));
            let in_chat = marks::visible(ctx, "chat").is_some_and(|rect| rect.contains(position));
            let on_map = !known
                && current.is_some_and(|(index, _)| steps[index].mark == CANVAS)
                && on_target;
            show.wrong_button = on_map && button == PointerButton::Primary;
            if reading && !on_card {
                // Человек уже у цели и пользуется ей.
                self.guide.show = None;
                marks::want(ctx, None);
                return;
            }
            if let Some((index, _)) =
                current.filter(|_| !on_card && !on_target && !in_chat && !show.stopped)
            {
                show.missed = Some((now, index));
            }
        }
        if let Some((_, index)) = show.missed.filter(|(at, _)| now - at > PATIENCE) {
            show.missed = None;
            show.stopped = current.is_some_and(|(current, _)| current == index);
        }
        let lost = show.missing.is_some_and(|since| now - since > PATIENCE);
        let answer = if show.stopped || lost && !modal {
            show.stopped = true;
            card(
                ctx,
                None,
                "",
                "Показ остановлен. Продолжить с нужного места?",
                &[("Продолжить", Answer::Continue), ("Хватит", Answer::Enough)],
            )
        } else if let Some((index, rect)) = current {
            spotlight(ctx, rect, modal);
            let step = &steps[index];
            let button = if step.reading {
                [("Понятно", Answer::Clear)]
            } else {
                [("Хватит", Answer::Enough)]
            };
            card(
                ctx,
                Some(rect),
                &counter(&steps, index),
                &step.text,
                &button,
            )
        } else if lost {
            let close = marks::visible(ctx, "close");
            close
                .into_iter()
                .for_each(|rect| spotlight(ctx, rect, modal));
            card(
                ctx,
                close,
                "",
                "Закройте окно, дальше покажу.",
                &[("Хватит", Answer::Enough)],
            )
        } else {
            None
        };
        match answer {
            Some(Answer::Enough) => self.stop_show(),
            Some(Answer::Clear) => self.guide.show = None,
            Some(Answer::Continue) => self.continue_show(),
            None => {}
        }
    }

    fn continue_show(&mut self) {
        let Some(show) = self.guide.show.take() else {
            return;
        };
        self.close_settings();
        self.sidebar.close_settings();
        self.menu.position = None;
        if let Err(error) = self.begin_show(show.place) {
            self.say(&format!("Показать не получится: {error}."), Vec::new());
        }
    }
}

fn clicked(ctx: &Context) -> Option<(egui::Pos2, PointerButton)> {
    ctx.input(|input| {
        let button = [PointerButton::Primary, PointerButton::Secondary]
            .into_iter()
            .find(|button| input.pointer.button_clicked(*button))?;
        Some((input.pointer.interact_pos()?, button))
    })
}

/// «Шаг 2 из 4»; у показа из одного шага счёта нет.
fn counter(steps: &[Step], index: usize) -> String {
    let total = steps.iter().filter(|step| !step.aside).count();
    if total < 2 || steps[index].aside {
        return String::new();
    }
    let number = steps[..=index].iter().filter(|step| !step.aside).count();
    format!("Шаг {number} из {total}")
}

fn spotlight(ctx: &Context, target: Rect, modal: bool) {
    let screen = ctx.viewport_rect();
    let hole = target.expand(4.0).intersect(screen);
    // Слой ниже подсказки, но выше окон: нажатий он не забирает.
    let painter = ctx.layer_painter(LayerId::new(
        Order::Foreground,
        Id::unique("poly_guide_light"),
    ));
    let shade = Color32::from_black_alpha(if modal { 77 } else { 115 });
    // Одна сетка без сглаживания: между отдельными прямоугольниками видны швы.
    let mut mesh = egui::Mesh::default();
    for rect in [
        Rect::from_min_max(screen.min, pos2(screen.right(), hole.top())),
        Rect::from_min_max(pos2(screen.left(), hole.bottom()), screen.max),
        Rect::from_min_max(pos2(screen.left(), hole.top()), hole.left_bottom()),
        Rect::from_min_max(hole.right_top(), pos2(screen.right(), hole.bottom())),
    ] {
        mesh.add_colored_rect(rect, shade);
    }
    painter.add(mesh);
    painter.rect_stroke(
        hole,
        CornerRadius::same(8),
        Stroke::new(2.0, Color32::WHITE),
        StrokeKind::Inside,
    );
}

/// Рядом с целью и не на ней. Открытое окно подсказка тоже старается не закрывать.
fn beside(ctx: &Context, target: Option<Rect>, size: Vec2) -> egui::Pos2 {
    let screen = ctx.viewport_rect().shrink(8.0);
    let Some(target) = target else {
        return pos2(
            screen.center().x - size.x * 0.5,
            screen.bottom() - size.y - 24.0,
        );
    };
    let sides = |rect: Rect| {
        [
            pos2(rect.right() + GAP, target.top()),
            pos2(rect.left() - GAP - size.x, target.top()),
        ]
    };
    let window = marks::visible(ctx, "window").map(sides);
    let fits = |at: &egui::Pos2| {
        let top =
            at.y.clamp(screen.top(), (screen.bottom() - size.y).max(screen.top()));
        let rect = Rect::from_min_size(pos2(at.x, top), size);
        at.x >= screen.left()
            && rect.right() <= screen.right()
            && !rect.intersects(target.expand(6.0))
            && (top - at.y).abs() < size.y
    };
    let above = [
        pos2(target.left(), target.bottom() + GAP),
        pos2(target.left(), target.top() - GAP - size.y),
    ];
    let places = window
        .into_iter()
        .flatten()
        .chain(sides(target))
        .chain(above);
    let at = places
        .into_iter()
        .find(fits)
        .unwrap_or(pos2(screen.right() - size.x, screen.bottom() - size.y));
    pos2(
        at.x,
        at.y.clamp(screen.top(), (screen.bottom() - size.y).max(screen.top())),
    )
}

fn card(
    ctx: &Context,
    target: Option<Rect>,
    count: &str,
    text: &str,
    buttons: &[(&str, Answer)],
) -> Option<Answer> {
    let size = ctx
        .memory(|memory| memory.area_rect(card_id()))
        .map_or(Vec2::new(WIDTH, 130.0), |rect| rect.size());
    let mut pressed = None;
    egui::Area::new(card_id())
        .order(Order::Tooltip)
        .fixed_pos(beside(ctx, target, size))
        .constrain(true)
        .show(ctx, |ui| {
            Frame::new()
                .fill(CARD_BG)
                .stroke(Stroke::new(1.0, CARD_BORDER))
                .corner_radius(8)
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(WIDTH - 34.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Поли")
                                .font(style::semibold(14.0))
                                .color(style::TEXT),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(count)
                                    .font(style::regular(12.0))
                                    .color(style::TEXT_DIM),
                            );
                        });
                    });
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(text)
                                .font(style::regular(14.0))
                                .color(style::TEXT),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        for (index, (label, _)) in buttons.iter().enumerate() {
                            let main = matches!(buttons[index].1, Answer::Clear | Answer::Continue);
                            if if main {
                                main_button(ui, label, true)
                            } else {
                                plain_button(ui, label)
                            } {
                                pressed = Some(index);
                            }
                        }
                    });
                });
        });
    Some(buttons[pressed?].1)
}

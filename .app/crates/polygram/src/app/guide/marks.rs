//! Метки: где на экране нарисованы кнопки, к которым ведёт показ.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::{Align, Context, Id, LayerId, Rect, Ui};

/// Сколько от места должно быть видно, чтобы вести к нему.
const ENOUGH: f32 = 30.0;

#[derive(Clone, Copy)]
struct Mark {
    rect: Rect,
    layer: LayerId,
    pass: u64,
}

#[derive(Clone, Default)]
struct Marks {
    /// Места текущего показа. Остальные не запоминаются.
    wanted: Arc<HashSet<String>>,
    seen: HashMap<String, Mark>,
    scrolled: HashSet<String>,
}

fn id() -> Id {
    Id::unique("poly_guide_marks")
}

/// Запоминает место кнопки, если показ её ищет, и прокручивает к ней список.
pub(crate) fn mark(ui: &Ui, name: &str, rect: Rect) {
    let (clip, pass) = (ui.clip_rect(), ui.ctx().cumulative_pass_nr());
    let scroll = ui.ctx().data_mut(|data| {
        let Some(marks) = data.get_temp_mut_or_default::<Option<Marks>>(id()).as_mut() else {
            return false;
        };
        if !marks.wanted.contains(name) {
            return false;
        }
        let shown = rect.intersect(clip);
        let enough = shown.width() > 0.0 && shown.height() >= rect.height().min(ENOUGH) * 0.8;
        if enough {
            let mark = Mark {
                rect: shown,
                layer: ui.layer_id(),
                pass,
            };
            marks.seen.insert(name.to_owned(), mark);
        }
        !enough && marks.scrolled.insert(name.to_owned())
    });
    if scroll {
        ui.scroll_to_rect(rect, Some(Align::Center));
        ui.ctx().request_repaint();
    }
}

pub(crate) fn mark_response(ui: &Ui, name: &str, response: &egui::Response) {
    mark(ui, name, response.rect);
}

/// Что ищет показ; без показа метки ничего не стоят.
pub(super) fn want(ctx: &Context, names: Option<HashSet<String>>) {
    ctx.data_mut(|data| {
        let marks = data.get_temp_mut_or_default::<Option<Marks>>(id());
        match (names, marks.as_mut()) {
            (None, _) => *marks = None,
            (Some(names), Some(marks)) if *marks.wanted == names => {}
            (Some(names), _) => {
                *marks = Some(Marks {
                    wanted: Arc::new(names),
                    ..Marks::default()
                })
            }
        }
    });
}

/// Место, которое нарисовано в этом кадре и ничем не закрыто.
pub(super) fn visible(ctx: &Context, name: &str) -> Option<Rect> {
    let mark = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Option<Marks>>(id())
            .as_ref()?
            .seen
            .get(name)
            .copied()
    })?;
    let covered = ctx
        .layer_id_at(mark.rect.center())
        .is_some_and(|top| top != mark.layer && top.order > egui::Order::Background);
    (mark.pass + 1 >= ctx.cumulative_pass_nr() && !covered).then_some(mark.rect)
}

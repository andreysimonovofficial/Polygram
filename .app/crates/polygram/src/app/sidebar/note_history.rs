//! Прежние версии заметки и удалённые заметки: посмотреть и вернуть.

use chrono::{Local, NaiveDateTime};
use egui::{Align, Frame, Label, Layout, Margin, RichText, ScrollArea, Ui, Vec2};
use polygram_canvas::modal;

use super::{
    day::day_line,
    note_files::{Deleted, Version},
    note_orders,
    notes_view::row,
    style,
};
use crate::app::controls::main_button;
use crate::app::{persistence, PolygramApp};

const ROW: f32 = 44.0;

pub struct History {
    /// Заметка, чьи версии открыты; без неё — удалённые заметки.
    note: Option<String>,
    versions: Vec<Version>,
    deleted: Vec<Deleted>,
    picked: usize,
    /// Прочитанный текст выбранной строки.
    text: Option<(usize, String)>,
}

fn when(time: NaiveDateTime) -> String {
    format!(
        "{}, {}",
        day_line(time.date(), Local::now().date_naive()),
        time.format("%H:%M")
    )
}

impl PolygramApp {
    pub(super) fn open_note_history(&mut self, note: Option<String>) {
        // Последние правки попадают в историю раньше, чем её показывают.
        self.store_notes();
        let vault = self.sidebar.notes.disk.vault();
        let versions = note
            .as_ref()
            .map(|id| vault.versions(id))
            .unwrap_or_default();
        let deleted = if note.is_none() {
            vault.deleted()
        } else {
            Vec::new()
        };
        self.sidebar.note_history = Some(History {
            note,
            versions,
            deleted,
            picked: 0,
            text: None,
        });
    }
}

impl History {
    fn len(&self) -> usize {
        if self.note.is_some() {
            self.versions.len()
        } else {
            self.deleted.len()
        }
    }

    fn text(&mut self) -> &str {
        let picked = self.picked;
        if self.text.as_ref().is_none_or(|(index, _)| *index != picked) {
            let text = match &self.note {
                Some(_) => self.versions.get(picked).map(Version::text),
                None => self
                    .deleted
                    .get(picked)
                    .map(|deleted| deleted.note.text.clone()),
            };
            self.text = Some((picked, text.unwrap_or_default()));
        }
        self.text.as_ref().map_or("", |(_, text)| text)
    }

    fn list(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 4.0;
        ScrollArea::vertical()
            .id_salt("note_history")
            .auto_shrink([false, false])
            .show_rows(ui, ROW, self.len(), |ui, range| {
                for index in range {
                    let (title, below) = match &self.note {
                        Some(_) => (when(self.versions[index].time), String::new()),
                        None => (
                            self.deleted[index].note.name(),
                            format!(
                                "Удалена {}",
                                when(self.deleted[index].deleted).to_lowercase()
                            ),
                        ),
                    };
                    if row(ui, ROW, &title, &below, index == self.picked) {
                        self.picked = index;
                    }
                }
            });
    }
}

pub fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(mut history) = app.sidebar.note_history.take() else {
        return;
    };
    let screen = ctx.content_rect();
    let size = Vec2::new(
        860.0_f32.min(screen.width() - 32.0),
        560.0_f32.min(screen.height() - 48.0),
    );
    let (mut close, mut back) = (false, false);
    let modal = egui::Modal::new(egui::Id::new("note_history"))
        .backdrop_color(egui::Color32::from_black_alpha(modal::MODAL_OVERLAY_ALPHA))
        .frame(modal::modal_frame());
    let shown = modal.show(ctx, |ui| {
        ui.set_width(size.x);
        ui.set_height(size.y);
        let (title, hint) = match &history.note {
            Some(_) => (
                "Прежние версии",
                "Нынешний текст при возврате тоже сохранится версией",
            ),
            None => ("Удалённые заметки", "Заметку можно вернуть в любой момент"),
        };
        close = crate::app::controls::head(ui, title, hint, None);
        let place = ui.available_rect_before_wrap();
        let place = egui::Rect::from_min_max(
            place.min + Vec2::new(20.0, 4.0),
            place.max - Vec2::splat(20.0),
        );
        let ui = &mut ui.new_child(
            egui::UiBuilder::new()
                .max_rect(place)
                .layout(Layout::top_down(Align::Min)),
        );
        if history.len() == 0 {
            let text = if history.note.is_some() {
                "Прежних версий пока нет. Они появляются сами, пока Вы пишете."
            } else {
                "Удалённых заметок нет."
            };
            ui.add_space(12.0);
            ui.label(
                RichText::new(text)
                    .font(style::regular(14.0))
                    .color(style::TEXT_MUTED),
            );
            return;
        }
        let height = ui.available_height();
        let wide = size.x >= 560.0;
        let list = if wide {
            Vec2::new(250.0, height)
        } else {
            Vec2::new(ui.available_width(), height * 0.35)
        };
        let layout = if wide {
            Layout::left_to_right(Align::Min)
        } else {
            Layout::top_down(Align::Min)
        };
        ui.with_layout(layout, |ui| {
            ui.allocate_ui_with_layout(list, Layout::top_down(Align::Min), |ui| {
                ui.set_width(list.x);
                history.list(ui);
            });
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(ui.available_size(), Layout::top_down(Align::Min), |ui| {
                back = main_button(
                    ui,
                    if history.note.is_some() {
                        "Вернуть эту версию"
                    } else {
                        "Вернуть заметку"
                    },
                    true,
                );
                ui.add_space(8.0);
                Frame::new()
                    .fill(modal::MODAL_INPUT_BG)
                    .corner_radius(8.0)
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt(("note_history_text", history.picked))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let text = note_orders::plain(history.text());
                                ui.add(
                                    Label::new(
                                        RichText::new(text)
                                            .font(style::regular(14.0))
                                            .color(style::TEXT),
                                    )
                                    .wrap(),
                                );
                            });
                    });
            });
        });
    });
    if back {
        let notes = &mut app.sidebar.notes;
        match history.note.clone() {
            Some(id) => {
                let text = history.text().to_owned();
                notes.rewrite(&id, text);
            }
            None => {
                let deleted = history.deleted.swap_remove(history.picked);
                notes.undelete(&deleted.id, deleted.note);
            }
        }
        persistence::save_now(app);
    } else if !close && !shown.should_close() {
        app.sidebar.note_history = Some(history);
    }
}

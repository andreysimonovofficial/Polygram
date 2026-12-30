//! Плюсик в чате: приложить заметку, цитату из неё, файл или путь к папке.

use std::{collections::BTreeSet, path::PathBuf};

use egui::{
    Align, CornerRadius, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2,
};
use polygram_canvas::modal;

use egui_lucide::Lucide;

use super::{
    notes_view::row,
    state::{ChatWidget, SidebarState},
    style,
};
use crate::app::claude::{show_tools, ToolsView};
use crate::app::controls::{self, main_button, plain_button};
use crate::app::{chat_actions::attachment, open_path::is_network, PolygramApp};

const ROW: f32 = 42.0;
/// Более длинную заметку агент дочитывает сам.
const INSIDE: usize = 20_000;

impl PolygramApp {
    /// Заметка или цитата из неё для сообщения в чате.
    pub(crate) fn note_widget(&self, id: &str, quote: Option<&str>) -> Option<ChatWidget> {
        let note = self.sidebar.notes.get(id)?;
        let text = quote.unwrap_or(&note.text);
        Some(ChatWidget::Note {
            id: id.to_owned(),
            title: note.name(),
            text: text.chars().take(INSIDE).collect(),
            quote: quote.is_some(),
        })
    }
}

/// Открытое окно скрепки.
pub enum Attach {
    Notes {
        query: String,
        open: Option<String>,
        checked: BTreeSet<String>,
    },
    Path {
        text: String,
        error: String,
    },
    /// Плагины и навыки узла: к сообщению они не прикладываются.
    Tools(ToolsView),
}

/// Скрепка. Возвращает `true`, если выбирают файлы.
pub(super) fn plus(ui: &mut Ui, state: &mut SidebarState, node: &str) -> bool {
    let mut pick = false;
    controls::attach_menu(ui, "Прикрепить", |ui| {
        ui.set_width(240.0);
        if controls::menu_item(ui, Some(Lucide::NotebookPen), "Заметка", false) {
            state.attach = Some(Attach::Notes {
                query: String::new(),
                open: None,
                checked: BTreeSet::new(),
            });
        }
        pick = controls::menu_item(ui, Some(Lucide::File), "Файл", false);
        if controls::menu_item(
            ui,
            Some(Lucide::FolderTree),
            "Путь к файлу или папке",
            false,
        ) {
            state.attach = Some(Attach::Path {
                text: String::new(),
                error: String::new(),
            });
        }
        if controls::menu_item(ui, Some(Lucide::Blocks), "Инструменты", false) {
            state.attach = Some(Attach::Tools(ToolsView::of(node)));
        }
    });
    pick
}

fn title(widget: &ChatWidget) -> String {
    match widget {
        ChatWidget::Note {
            title, quote: true, ..
        } => format!("Цитата: {title}"),
        ChatWidget::Note { title, .. } => format!("Заметка: {title}"),
        ChatWidget::Image { title, .. }
        | ChatWidget::File { title, .. }
        | ChatWidget::Comparison { title, .. } => title.clone(),
        _ => "Вложение".to_owned(),
    }
}

/// Приложенное, каждое можно убрать отдельно.
pub(super) fn chips(ui: &mut Ui, state: &mut SidebarState, height: f32) {
    let mut removed = None;
    ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
        ScrollArea::horizontal()
            .id_salt("attachments")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (index, widget) in state.pending_attachments.iter().enumerate() {
                        let label: String = title(widget).chars().take(40).collect();
                        if controls::chip(ui, &label).on_hover_text("Убрать").clicked() {
                            removed = Some(index);
                        }
                    }
                });
            });
    });
    if let Some(index) = removed {
        state.pending_attachments.remove(index);
    }
}

/// Путь, как его вставляют из Проводника: с кавычками и пробелами по краям.
fn typed_path(text: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(text.trim().trim_matches('"').trim());
    if path.as_os_str().is_empty() {
        return Err(String::new());
    }
    if is_network(&path) {
        return Err("Это сетевой путь. Скопируйте файл на этот компьютер.".to_owned());
    }
    if !path.is_absolute() {
        return Err("Нужен полный путь, например C:\\Документы\\План.docx".to_owned());
    }
    if !path.exists() {
        return Err("По этому пути ничего нет.".to_owned());
    }
    Ok(path)
}

struct Shown {
    close: bool,
    add: Vec<ChatWidget>,
}

/// Поля окна: шапка отступает так же.
const EDGE: Margin = Margin {
    left: 24,
    top: 4,
    right: 24,
    bottom: 20,
};

fn show_notes(
    ui: &mut Ui,
    app: &mut PolygramApp,
    query: &mut String,
    open: &mut Option<String>,
    checked: &mut BTreeSet<String>,
) -> Shown {
    let mut shown = Shown {
        close: controls::head(
            ui,
            "Прикрепить заметку",
            "Отметьте заметки или выделите в тексте нужную цитату",
            None,
        ),
        add: Vec::new(),
    };
    let mut quote = None;
    Frame::new().inner_margin(EDGE).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(8.0);
        let room = ui.available_size() - Vec2::new(0.0, controls::HEIGHT + 16.0);
        let (place, _) = ui.allocate_exact_size(room, Sense::hover());
        // На узком окне текст заметки стоит под списком.
        let (list, text) = if room.x >= 620.0 {
            (
                Rect::from_min_size(place.min, Vec2::new(320.0, room.y)),
                Rect::from_min_max(place.min + Vec2::new(336.0, 0.0), place.max),
            )
        } else {
            let (top, bottom) = place.split_top_bottom_at_fraction(0.5);
            (
                top.with_max_y(top.bottom() - 8.0),
                bottom.with_min_y(bottom.top() + 8.0),
            )
        };
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(list)
                .layout(Layout::top_down(Align::Min)),
            |ui| notes_list(ui, app, query, open, checked),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(text)
                .layout(Layout::top_down(Align::Min)),
            |ui| quote = note_text(ui, app, open.as_deref()),
        );
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = if checked.is_empty() {
                "Прикрепить".to_owned()
            } else {
                format!("Прикрепить: {}", checked.len())
            };
            if main_button(ui, &label, !checked.is_empty()) {
                shown.add = checked
                    .iter()
                    .filter_map(|id| app.note_widget(id, None))
                    .collect();
            }
            if let Some((id, part)) = quote {
                if plain_button(ui, "Прикрепить цитату") {
                    shown.add = app
                        .note_widget(&id, Some(part.trim()))
                        .into_iter()
                        .collect();
                }
            }
        });
    });
    shown
}

fn notes_list(
    ui: &mut Ui,
    app: &PolygramApp,
    query: &mut String,
    open: &mut Option<String>,
    checked: &mut BTreeSet<String>,
) {
    controls::search(ui, query, "Найти в заметках");
    let notes = &app.sidebar.notes;
    let ids = notes.search(query.trim(), |_| true);
    if ids.is_empty() {
        ui.label(
            RichText::new("Ничего не найдено")
                .font(style::regular(14.0))
                .color(style::TEXT_DIM),
        );
        return;
    }
    ui.spacing_mut().item_spacing.y = 4.0;
    ScrollArea::vertical()
        .id_salt("attach_notes")
        .auto_shrink([false, false])
        .show_rows(ui, ROW, ids.len(), |ui, range| {
            for id in &ids[range] {
                let Some(note) = notes.get(id) else { continue };
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), ROW),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let mut on = checked.contains(id);
                        if controls::checkbox(ui, &mut on, "").changed() {
                            if on {
                                checked.insert(id.clone())
                            } else {
                                checked.remove(id)
                            };
                        }
                        let owner = app
                            .sidebar
                            .catalog
                            .get(&note.owner)
                            .map(|owner| owner.name.clone())
                            .unwrap_or_default();
                        if row(ui, ROW, &note.name(), &owner, open.as_ref() == Some(id)) {
                            *open = Some(id.clone());
                        }
                    },
                );
            }
        });
}

/// Текст открытой заметки. Возвращает выделенную цитату.
fn note_text(ui: &mut Ui, app: &PolygramApp, open: Option<&str>) -> Option<(String, String)> {
    let room = ui.available_rect_before_wrap();
    ui.painter().rect(
        room,
        CornerRadius::same(4),
        style::INPUT_BG,
        Stroke::new(1.0, style::BORDER),
        StrokeKind::Inside,
    );
    let Some((id, note)) = open.and_then(|id| Some((id, app.sidebar.notes.get(id)?))) else {
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(room)
                .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
            |ui| {
                ui.label(
                    RichText::new("Нажмите на заметку, чтобы прочитать её")
                        .font(style::regular(14.0))
                        .color(style::TEXT_DIM),
                );
            },
        );
        return None;
    };
    let text = super::note_orders::plain(&note.text);
    let mut quote = None;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(room.shrink(12.0))
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ScrollArea::vertical()
                .id_salt(("attach_text", id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let field = controls::bare_area(&mut text.as_str())
                        .id_salt(("attach_quote", id))
                        .show(ui);
                    let picked = field
                        .state
                        .cursor
                        .char_range()
                        .map(|range| range.as_sorted_char_range())
                        .filter(|range| range.start != range.end);
                    if let Some(range) = picked {
                        let part: String = text
                            .chars()
                            .skip(range.start.0)
                            .take(range.end.0 - range.start.0)
                            .collect();
                        quote =
                            Some((id.to_owned(), part)).filter(|(_, part)| !part.trim().is_empty());
                    }
                });
        },
    );
    quote
}

fn show_path(ui: &mut Ui, text: &mut String, error: &mut String) -> Shown {
    let mut shown = Shown {
        close: controls::head(ui, "Путь к файлу или папке", "Агент откроет их сам", None),
        add: Vec::new(),
    };
    Frame::new().inner_margin(EDGE).show(ui, |ui| {
        let field = ui.add(controls::field(text).hint_text("C:\\Документы\\План.docx"));
        if field.changed() {
            error.clear();
        }
        if !error.is_empty() {
            ui.label(
                RichText::new(error.as_str())
                    .font(style::regular(12.0))
                    .color(style::LIVE_RED),
            );
        }
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let entered =
                field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if main_button(ui, "Прикрепить", !text.trim().is_empty()) || entered {
                match typed_path(text) {
                    Ok(path) => shown.add = vec![attachment(&path)],
                    Err(why) => *error = why,
                }
            }
            if plain_button(ui, "Выбрать папку") {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Папка для агента")
                    .pick_folder()
                {
                    *text = path.to_string_lossy().into_owned();
                }
            }
        });
    });
    shown
}

pub fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(mut attach) = app.sidebar.attach.take() else {
        return;
    };
    let screen = ctx.content_rect();
    let wish = match attach {
        Attach::Notes { .. } => Vec2::new(860.0, 560.0),
        Attach::Tools(_) => Vec2::new(640.0, 600.0),
        Attach::Path { .. } => Vec2::new(480.0, 0.0),
    };
    let size = Vec2::new(
        wish.x.min(screen.width() - 48.0),
        wish.y.min(screen.height() - 64.0),
    );
    let window = egui::Modal::new(egui::Id::new("attach"))
        .backdrop_color(egui::Color32::from_black_alpha(modal::MODAL_OVERLAY_ALPHA))
        .frame(modal::modal_frame());
    let window = window.show(ctx, |ui| {
        ui.set_width(size.x);
        if size.y > 0.0 {
            ui.set_height(size.y);
        }
        match &mut attach {
            Attach::Notes {
                query,
                open,
                checked,
            } => show_notes(ui, app, query, open, checked),
            Attach::Path { text, error } => show_path(ui, text, error),
            Attach::Tools(view) => Shown {
                close: show_tools(ui, app, view),
                add: Vec::new(),
            },
        }
    });
    let done = window.inner.close || !window.inner.add.is_empty() || window.should_close();
    for widget in window.inner.add {
        if !app.sidebar.pending_attachments.contains(&widget) {
            app.sidebar.pending_attachments.push(widget);
        }
    }
    if !done {
        app.sidebar.attach = Some(attach);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_from_explorer_is_taken_and_strange_ones_are_refused() {
        let here = std::env::temp_dir();
        assert_eq!(
            typed_path(&format!(" \"{}\" ", here.display())).unwrap(),
            here
        );
        assert!(typed_path("Документы").unwrap_err().contains("полный путь"));
        assert!(typed_path(r"\\сервер\папка")
            .unwrap_err()
            .contains("сетевой"));
        assert!(typed_path(&here.join("нет такого файла").to_string_lossy()).is_err());
    }
}

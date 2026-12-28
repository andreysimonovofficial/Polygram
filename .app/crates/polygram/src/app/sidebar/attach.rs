//! Плюсик в чате: приложить заметку, цитату из неё, файл или путь к папке.

use std::{collections::BTreeSet, path::PathBuf};

use egui::{Align, Layout, RichText, ScrollArea, TextEdit, Ui, Vec2};
use polygram_canvas::modal;

use super::{
    meeting::{main_button, plain_button},
    notes_view::row,
    state::{ChatWidget, SidebarState},
    style,
    todo::{search_field, text_field},
};
use crate::app::{chat_actions::attachment, open_path::is_network, PolygramApp};

const ROW: f32 = 42.0;

/// Открытое окно вложений.
pub enum Attach {
    Notes { query: String, open: Option<String>, checked: BTreeSet<String> },
    Path { text: String, error: String },
}

/// Кнопка «+». Возвращает `true`, если выбирают файлы.
pub(super) fn plus(ui: &mut Ui, state: &mut SidebarState, files: bool) -> bool {
    let mut pick = false;
    let icon = egui_lucide::Lucide::Plus.color(style::TEXT_SECONDARY).size(13.0).image();
    let button = egui::containers::menu::MenuButton::from_button(egui::Button::image(icon).small());
    let (button, _) = button.ui(ui, |ui| {
        ui.set_min_width(200.0);
        if ui.button("Заметка").clicked() {
            state.attach = Some(Attach::Notes { query: String::new(), open: None, checked: BTreeSet::new() });
        }
        if files {
            pick = ui.button("Файл").clicked();
            if ui.button("Путь к файлу или папке").clicked() {
                state.attach = Some(Attach::Path { text: String::new(), error: String::new() });
            }
        }
    });
    button.on_hover_text("Приложить заметку или файл");
    pick
}

fn title(widget: &ChatWidget) -> String {
    match widget {
        ChatWidget::Note { title, quote: true, .. } => format!("Цитата: {title}"),
        ChatWidget::Note { title, .. } => format!("Заметка: {title}"),
        ChatWidget::Image { title, .. } | ChatWidget::File { title, .. } | ChatWidget::Comparison { title, .. } => title.clone(),
        _ => "Вложение".to_owned(),
    }
}

/// Приложенное, каждое можно убрать отдельно.
pub(super) fn chips(ui: &mut Ui, state: &mut SidebarState, height: f32) {
    let mut removed = None;
    ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
        ScrollArea::horizontal().id_salt("attachments").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (index, widget) in state.pending_attachments.iter().enumerate() {
                    let label: String = title(widget).chars().take(40).collect();
                    let text = RichText::new(format!("{label}  ×")).font(style::regular(11.5)).color(style::TEXT_SECONDARY);
                    if ui.add(egui::Button::new(text).small().fill(style::PAUSE_BG)).on_hover_text("Убрать").clicked() {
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

fn show_notes(ui: &mut Ui, app: &mut PolygramApp, query: &mut String, open: &mut Option<String>, checked: &mut BTreeSet<String>, size: Vec2) -> Shown {
    let mut shown = Shown { close: modal::header(ui, "Прикрепить заметку", "Отметьте заметки галочкой или выделите в тексте нужную цитату", None), add: Vec::new() };
    let notes = &app.sidebar.notes;
    let ids = notes.search(query.trim(), |_| true);
    let height = ui.available_height() - 44.0;
    let wide = size.x >= 560.0;
    let mut quote = None;
    let list = if wide { Vec2::new(290.0, height) } else { Vec2::new(ui.available_width(), height * 0.45) };
    let layout = if wide { Layout::left_to_right(Align::Min) } else { Layout::top_down(Align::Min) };
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), height), layout, |ui| {
        ui.allocate_ui_with_layout(list, Layout::top_down(Align::Min), |ui| {
            ui.set_width(list.x);
            search_field(ui, query, "Найти в заметках");
            ui.add_space(6.0);
            if ids.is_empty() {
                ui.label(RichText::new("Ничего не найдено").font(style::regular(12.5)).color(style::TEXT_DIM));
            }
            ui.spacing_mut().item_spacing.y = 2.0;
            ScrollArea::vertical().id_salt("attach_notes").auto_shrink([false, false]).show_rows(ui, ROW, ids.len(), |ui, range| {
                for id in &ids[range] {
                    let Some(note) = notes.get(id) else { continue };
                    ui.horizontal(|ui| {
                        let mut on = checked.contains(id);
                        if ui.checkbox(&mut on, "").changed() {
                            if on { checked.insert(id.clone()) } else { checked.remove(id) };
                        }
                        let owner = app.sidebar.catalog.get(&note.owner).map(|owner| owner.name.clone()).unwrap_or_default();
                        if row(ui, ROW, &note.name(), &owner, open.as_ref() == Some(id)) {
                            *open = Some(id.clone());
                        }
                    });
                }
            });
        });
        ui.add_space(14.0);
        ui.allocate_ui_with_layout(ui.available_size(), Layout::top_down(Align::Min), |ui| {
            let Some((id, note)) = open.as_ref().and_then(|id| Some((id, notes.get(id)?))) else {
                ui.label(RichText::new("Нажмите на заметку, чтобы прочитать её здесь").font(style::regular(12.5)).color(style::TEXT_DIM));
                return;
            };
            let text = super::note_orders::plain(&note.text);
            ScrollArea::vertical().id_salt(("attach_text", id)).auto_shrink([false, false]).show(ui, |ui| {
                let field = TextEdit::multiline(&mut text.as_str())
                    .id_salt(("attach_quote", id))
                    .font(style::regular(13.5))
                    .text_color(style::TEXT)
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .show(ui);
                let picked = field.state.cursor.char_range().map(|range| range.as_sorted_char_range()).filter(|range| range.start != range.end);
                if let Some(range) = picked {
                    let part: String = text.chars().skip(range.start.0).take(range.end.0 - range.start.0).collect();
                    quote = Some((id.clone(), part)).filter(|(_, part)| !part.trim().is_empty());
                }
            });
        });
    });
    ui.add_space(10.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let label = if checked.is_empty() { "Прикрепить".to_owned() } else { format!("Прикрепить: {}", checked.len()) };
        if main_button(ui, &label, !checked.is_empty()) {
            shown.add = checked.iter().filter_map(|id| app.note_widget(id, None)).collect();
        }
        if let Some((id, part)) = quote {
            if plain_button(ui, "Прикрепить цитату") {
                shown.add = app.note_widget(&id, Some(part.trim())).into_iter().collect();
            }
        }
    });
    shown
}

fn show_path(ui: &mut Ui, text: &mut String, error: &mut String) -> Shown {
    let mut shown = Shown { close: modal::header(ui, "Путь к файлу или папке", "Агент откроет их сам", None), add: Vec::new() };
    let field = text_field(ui, text, "C:\\Документы\\План.docx", ui.available_width(), 10);
    if field.changed() {
        error.clear();
    }
    if !error.is_empty() {
        ui.label(RichText::new(error.as_str()).font(style::regular(12.5)).color(style::LIVE_RED));
    }
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if main_button(ui, "Прикрепить", !text.trim().is_empty()) || entered {
            match typed_path(text) {
                Ok(path) => shown.add = vec![attachment(&path)],
                Err(why) => *error = why,
            }
        }
        if plain_button(ui, "Выбрать папку") {
            if let Some(path) = rfd::FileDialog::new().set_title("Папка для агента").pick_folder() {
                *text = path.to_string_lossy().into_owned();
            }
        }
    });
    shown
}

pub fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(mut attach) = app.sidebar.attach.take() else { return };
    let screen = ctx.content_rect();
    let wish = if matches!(attach, Attach::Notes { .. }) { Vec2::new(860.0, 560.0) } else { Vec2::new(480.0, 0.0) };
    let size = Vec2::new(wish.x.min(screen.width() - 48.0), wish.y.min(screen.height() - 64.0));
    let window = egui::Modal::new(egui::Id::new("attach")).backdrop_color(egui::Color32::from_black_alpha(modal::MODAL_OVERLAY_ALPHA)).frame(modal::modal_frame());
    let window = window.show(ctx, |ui| {
        ui.set_width(size.x);
        if size.y > 0.0 {
            ui.set_height(size.y);
        }
        match &mut attach {
            Attach::Notes { query, open, checked } => show_notes(ui, app, query, open, checked, size),
            Attach::Path { text, error } => show_path(ui, text, error),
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
        assert_eq!(typed_path(&format!(" \"{}\" ", here.display())).unwrap(), here);
        assert!(typed_path("Документы").unwrap_err().contains("полный путь"));
        assert!(typed_path(r"\\сервер\папка").unwrap_err().contains("сетевой"));
        assert!(typed_path(&here.join("нет такого файла").to_string_lossy()).is_err());
    }
}

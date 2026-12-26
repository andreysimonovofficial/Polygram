//! Вкладка «Заметки»: список с поиском и открытая заметка.

use std::path::Path;

use egui::{CornerRadius, CursorIcon, Frame, Label, Margin, RichText, Sense, TextEdit, Ui, Vec2};

use super::{
    markdown::{self, Link},
    model::USER_ROOT_ID,
    notes::{Asked, Notes},
    state::SidebarState,
    style, text,
};

/// Уже этой ширины список и заметка показываются по очереди.
const WIDE: f32 = 640.0;
const LIST: f32 = 240.0;
const ROW: f32 = 42.0;

pub(super) fn render_tab(ui: &mut Ui, state: &mut SidebarState, target_id: &str) {
    let mut notes = std::mem::take(&mut state.notes);
    let wide = ui.available_width() > WIDE;
    // Открытая заметка соседнего узла не остаётся на экране после выбора другого.
    let foreign = |id: &String| notes.get(id).is_none_or(|note| target_id != USER_ROOT_ID && note.owner != target_id);
    if notes.open.as_ref().is_some_and(foreign) {
        notes.open = None;
    }
    if wide || notes.open.is_none() {
        toolbar(ui, &mut notes, target_id);
    }
    if !notes.notice.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&notes.notice).font(style::regular(12.5)).color(style::TEXT_SECONDARY));
            if ui.small_button("Закрыть").clicked() {
                notes.notice.clear();
            }
        });
        ui.add_space(6.0);
    }
    if wide {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 22.0;
            let height = ui.available_height();
            ui.allocate_ui(Vec2::new(LIST, height), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(LIST);
                    list(ui, state, &mut notes, target_id);
                });
            });
            ui.vertical(|ui| article(ui, state, &mut notes, false));
        });
    } else if notes.open.is_some() {
        article(ui, state, &mut notes, true);
    } else {
        list(ui, state, &mut notes, target_id);
    }
    state.notes = notes;
}

fn toolbar(ui: &mut Ui, notes: &mut Notes, target_id: &str) {
    super::todo::search_field(ui, &mut notes.query, "Найти в заметках");
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button("Новая заметка").clicked() {
            notes.new_note(target_id, "Без названия");
        }
        if notes.importing.is_some() {
            ui.label(RichText::new("Загружаю папку…").font(style::regular(12.5)).color(style::TEXT_MUTED));
        } else if ui.button("Загрузить из Obsidian").clicked() {
            notes.asked = Some(Asked::Import { owner: target_id.to_owned() });
        }
    });
    ui.add_space(8.0);
}

fn list(ui: &mut Ui, state: &SidebarState, notes: &mut Notes, target_id: &str) {
    let ids = notes.list(target_id).to_vec();
    if ids.is_empty() {
        let hint = if notes.query.trim().is_empty() { "Заметок пока нет" } else { "Ничего не найдено" };
        ui.label(RichText::new(hint).font(style::regular(12.5)).color(style::TEXT_DIM));
        return;
    }
    ui.spacing_mut().item_spacing.y = 2.0;
    let mut opened = None;
    egui::ScrollArea::vertical().id_salt(("notes_list", target_id)).auto_shrink([false, false]).show_rows(ui, ROW, ids.len(), |ui, range| {
        for id in &ids[range] {
            let Some(note) = notes.get(id) else { continue };
            let (rect, row) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
            let picked = notes.open.as_ref() == Some(id);
            if picked || row.hovered() {
                let fill = if picked { style::HOVER_BG } else { style::INPUT_BG };
                ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
            }
            let owner = state.node_names.get(&note.owner).filter(|_| target_id == USER_ROOT_ID);
            let place = [owner.map(String::as_str), note.folder.rsplit('/').next()].into_iter().flatten().filter(|text| !text.is_empty());
            let place = place.collect::<Vec<_>>().join(" / ");
            let inner = rect.shrink2(Vec2::new(8.0, 4.0));
            let (top, bottom) = if place.is_empty() { (inner, inner) } else { inner.split_top_bottom_at_fraction(0.55) };
            text::paint_single_line(ui, top, &note.title, style::medium(13.0), style::TEXT);
            if !place.is_empty() {
                text::paint_single_line(ui, bottom, &place, style::regular(11.0), style::TEXT_DIM);
            }
            let title = note.title.clone();
            row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
            if row.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                opened = Some(id.clone());
            }
        }
    });
    if let Some(id) = opened {
        notes.show(&id);
    }
}

fn article(ui: &mut Ui, state: &mut SidebarState, notes: &mut Notes, narrow: bool) {
    let Some((id, note)) = notes.open.clone().and_then(|id| Some((id.clone(), notes.items().get(&id)?.clone()))) else {
        ui.label(RichText::new("Выберите заметку слева").font(style::regular(12.5)).color(style::TEXT_DIM));
        return;
    };
    ui.horizontal_wrapped(|ui| {
        if narrow && ui.button("Все заметки").clicked() {
            notes.open = None;
        }
        if ui.button(if notes.editing { "Готово" } else { "Править" }).clicked() {
            notes.editing = !notes.editing;
        }
        if ui.button("Вложение").clicked() {
            notes.asked = Some(Asked::Attach { note: id.clone() });
        }
        if !notes.confirm_delete {
            notes.confirm_delete = ui.button("Удалить").clicked();
        } else if ui.button("Точно удалить").clicked() {
            notes.delete(&id);
        } else if ui.button("Оставить").clicked() {
            notes.confirm_delete = false;
        }
    });
    ui.add_space(8.0);
    if notes.get(&id).is_none() {
        return;
    }
    let title = ui.add(
        TextEdit::singleline(&mut notes.title_input)
            .id_salt(("note_title", &id))
            .font(style::semibold(20.0))
            .text_color(style::TEXT)
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(f32::INFINITY),
    );
    if title.lost_focus() || !title.has_focus() && notes.title_input != note.title {
        let title = notes.title_input.clone();
        notes.rename(&id, &title);
        notes.title_input = notes.get(&id).map(|note| note.title.clone()).unwrap_or_default();
    }
    if !note.folder.is_empty() {
        ui.add(Label::new(RichText::new(&note.folder).font(style::regular(11.5)).color(style::TEXT_DIM)).truncate());
    }
    ui.add_space(8.0);
    egui::ScrollArea::vertical().id_salt(("note", &id, notes.editing)).auto_shrink([false, false]).show(ui, |ui| {
        if notes.editing {
            let mut text = note.text.clone();
            let field = TextEdit::multiline(&mut text)
                .id_salt(("note_text", &id))
                .hint_text("Текст заметки. Ссылка на другую заметку: [[Название]]")
                .font(style::regular(13.5))
                .text_color(style::AGENT_TEXT)
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .desired_width(f32::INFINITY)
                .desired_rows(16);
            if ui.add(field).changed() {
                notes.write(&id, text);
            }
            return;
        }
        let mut image = |ui: &mut Ui, name: &str| draw_image(ui, state, notes.file(name).as_deref());
        if let Some(link) = markdown::render(ui, &note.text, style::AGENT_TEXT, 13.5, &mut image) {
            notes.asked = Some(Asked::Follow { link, note: Some(id.clone()) });
        }
        ui.add_space(18.0);
        ui.label(RichText::new("Ссылаются сюда").font(style::semibold(12.5)).color(style::TEXT_MUTED));
        let sources = notes.linked_from(&id);
        if sources.is_empty() {
            ui.label(RichText::new("Пока никто").font(style::regular(12.5)).color(style::TEXT_DIM));
        }
        for source in sources {
            let title = notes.get(&source).map(|note| note.title.clone()).unwrap_or_default();
            if ui.link(RichText::new(title).font(style::regular(13.0)).color(style::TEXT)).clicked() {
                notes.show(&source);
            }
        }
        ui.add_space(24.0);
    });
}

/// Рисует картинку из файла. `false` — её нет или она не читается: тогда видна обычная ссылка.
pub(super) fn draw_image(ui: &mut Ui, state: &mut SidebarState, path: Option<&Path>) -> bool {
    let Some(path) = path.and_then(Path::to_str) else { return false };
    let Ok((texture, size)) = state.image_cache.load(ui.ctx(), path, path) else { return false };
    let image = egui::Image::new((texture.id(), size)).max_width(ui.available_width().min(size.x)).max_height(420.0).corner_radius(5.0);
    let picture = ui.add(image.sense(Sense::click())).on_hover_text("Открыть").on_hover_cursor(CursorIcon::PointingHand);
    if picture.clicked() {
        state.follow = Some(Link::File(path.to_owned()));
    }
    ui.add_space(6.0);
    true
}

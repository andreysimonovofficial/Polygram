//! Список заметок и открытая заметка: общие для вкладки узла и экрана «Заметки».

use std::{collections::HashMap, path::Path};

use egui::{CornerRadius, CursorIcon, Frame, Label, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};

use egui_lucide::Lucide;

use crate::app::controls::{self, main_button, plain_button};
use super::{
    markdown::Link,
    model::USER_ROOT_ID,
    note_editor,
    note_mention::Marks,
    note_orders::{self, Order},
    notes::{Asked, Notes},
    state::SidebarState,
    style, text,
    todo::Stage,
};

/// Уже этой ширины список и заметка показываются по очереди.
const WIDE: f32 = 640.0;
const LIST: f32 = 240.0;
const ROW: f32 = 42.0;

pub(super) fn render_tab(ui: &mut Ui, state: &mut SidebarState, target_id: &str) {
    let mut notes = std::mem::take(&mut state.notes);
    let wide = ui.available_width() > WIDE;
    let mut marks = state.catalog.metrics_of(target_id);
    marks.push(target_id.to_owned());
    // Открытая заметка соседнего узла не остаётся на экране после выбора другого.
    if let Some(id) = notes.open.clone() {
        let here = target_id == USER_ROOT_ID || notes.get(&id).is_some_and(|note| note.owner == target_id);
        if notes.get(&id).is_none() || !here && !marks.iter().any(|mark| notes.marked().get(mark).is_some_and(|ids| ids.contains(&id))) {
            notes.open = None;
        }
    }
    if wide || notes.open.is_none() {
        toolbar(ui, &mut notes, target_id);
    }
    notice(ui, &mut notes);
    if wide {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            let height = ui.available_height();
            ui.allocate_ui(Vec2::new(LIST, height), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(LIST);
                    list(ui, state, &mut notes, target_id, &marks);
                });
            });
            ui.vertical(|ui| article(ui, state, &mut notes, None, true));
        });
    } else if notes.open.is_some() {
        article(ui, state, &mut notes, Some("Все заметки"), true);
    } else {
        list(ui, state, &mut notes, target_id, &marks);
    }
    state.notes = notes;
}

pub(super) fn notice(ui: &mut Ui, notes: &mut Notes) {
    if notes.notice.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&notes.notice).font(style::regular(12.0)).color(style::TEXT_SECONDARY));
        if controls::low_button(ui, "Закрыть") {
            notes.notice.clear();
        }
    });
    ui.add_space(8.0);
}

/// Поиск, а рядом белый «+»: новая заметка.
pub(super) fn search_and_new(ui: &mut Ui, notes: &mut Notes, target_id: &str) {
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), controls::HEIGHT), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = controls::GAP;
        if controls::main_icon(ui, Lucide::Plus, "Новая заметка").clicked() {
            notes.new_note(target_id, "");
        }
        controls::search(ui, &mut notes.query, "Найти в заметках");
    });
}

fn toolbar(ui: &mut Ui, notes: &mut Notes, target_id: &str) {
    search_and_new(ui, notes, target_id);
    ui.add_space(8.0);
}

/// Строка списка: название и подпись под ним.
pub(super) fn row(ui: &mut Ui, height: f32, title: &str, below: &str, picked: bool) -> bool {
    let (rect, row) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    if picked || row.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(4), if picked { style::HOVER_BG } else { style::INPUT_BG });
    }
    let inner = rect.shrink2(Vec2::new(8.0, 4.0));
    let (top, bottom) = if below.is_empty() { (inner, inner) } else { inner.split_top_bottom_at_fraction(0.55) };
    text::paint_single_line(ui, top, title, style::medium(14.0), style::TEXT);
    if !below.is_empty() {
        text::paint_single_line(ui, bottom, below, style::regular(12.0), style::TEXT_DIM);
    }
    let title = title.to_owned();
    row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
    row.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn list(ui: &mut Ui, state: &SidebarState, notes: &mut Notes, target_id: &str, marks: &[String]) {
    let ids = notes.list(target_id, marks).to_vec();
    if ids.is_empty() {
        let hint = if notes.query.trim().is_empty() { "Заметок пока нет" } else { "Ничего не найдено" };
        ui.label(RichText::new(hint).font(style::regular(12.0)).color(style::TEXT_DIM));
        return;
    }
    ui.spacing_mut().item_spacing.y = 4.0;
    let mut opened = None;
    egui::ScrollArea::vertical().id_salt(("notes_list", target_id)).auto_shrink([false, false]).show_rows(ui, ROW, ids.len(), |ui, range| {
        for id in &ids[range] {
            let Some(note) = notes.get(id) else { continue };
            let owner = (target_id == USER_ROOT_ID || note.owner != target_id).then(|| state.catalog.get(&note.owner)).flatten();
            let place = [owner.map(|owner| owner.name.as_str()), note.folder.rsplit('/').next()].into_iter().flatten().filter(|text| !text.is_empty());
            let place = place.collect::<Vec<_>>().join(" / ");
            if row(ui, ROW, &note.name(), &place, notes.open.as_ref() == Some(id)) {
                opened = Some(id.clone());
            }
        }
    });
    if let Some(id) = opened {
        notes.show(&id);
    }
}

/// Как идут задачи, которые уже передали из заметки.
fn stages(state: &SidebarState, note: &str) -> HashMap<String, Stage> {
    let items = state.todos.values().flatten().filter(|item| item.note.as_deref() == Some(note));
    items.map(|item| (item.id.clone(), state.stage(item))).collect()
}

/// Правка строки заметки меняет и задачу, которой эта строка стала.
fn follow_edit(state: &mut SidebarState, before: &str, after: &str) {
    let catalog = state.catalog.clone();
    let old = note_orders::orders(before, &catalog);
    for order in note_orders::orders(after, &catalog) {
        let Some(todo) = &order.todo else { continue };
        let changed = old.iter().any(|known| known.todo.as_ref() == Some(todo) && known.text != order.text);
        if changed && !order.text.is_empty() {
            if let Some(item) = state.todo_mut(todo) {
                item.title = order.text;
            }
        }
    }
}

fn text_id(note: &str) -> egui::Id {
    egui::Id::new(("note_text", note))
}

/// Поле с текстом заметки. Возвращает новый текст, если его изменили.
pub(super) fn text_field(ui: &mut Ui, state: &mut SidebarState, notes: &mut Notes, id: &str, now: &str, focus: bool, hint: &str) -> Option<String> {
    let field = text_id(id);
    if focus {
        note_editor::focus_end(ui.ctx(), field, now);
    }
    let mut text = now.to_owned();
    let ctx = ui.ctx().clone();
    let (catalog, stages) = (state.catalog.clone(), stages(state, id));
    let marks = Marks { catalog: &catalog, stages: &stages };
    let mut missing = Vec::new();
    let mut picture = |name: &str| {
        let path = notes.file(name);
        if path.is_none() {
            missing.push(name.to_owned());
        }
        note_editor::load(&ctx, state, path)
    };
    let output = note_editor::show(ui, field, &mut text, 14.0, hint, &mut picture, marks);
    missing.iter().for_each(|name| notes.want(name));
    if ctx.memory(|memory| memory.has_focus(field)) {
        notes.writing_now = Some(id.to_owned());
    }
    if output.changed {
        follow_edit(state, now, &text);
    }
    if let Some(link) = output.link {
        notes.asked = Some(Asked::Follow { link, note: Some(id.to_owned()) });
    }
    if let Some(mark) = output.mention {
        notes.asked = Some(Asked::Mark(mark));
    }
    output.changed.then_some(text)
}

/// Открытая заметка. `back` — подпись кнопки возврата к списку, когда он не виден рядом.
pub(super) fn article(ui: &mut Ui, state: &mut SidebarState, notes: &mut Notes, back: Option<&str>, orders_below: bool) {
    let Some((id, note)) = notes.open.clone().and_then(|id| Some((id.clone(), notes.items().get(&id)?.clone()))) else {
        ui.label(RichText::new("Выберите заметку слева").font(style::regular(12.0)).color(style::TEXT_DIM));
        return;
    };
    ui.horizontal_wrapped(|ui| {
        if back.is_some_and(|label| controls::button(ui, Some(Lucide::ArrowLeft), label).clicked()) {
            notes.open = None;
        }
        if controls::icon(ui, Lucide::AtSign, "Отметить отдел, процесс или показатель. То же самое делает знак «@»").clicked() {
            let mut text = note.text.clone();
            note_editor::begin_mention(ui.ctx(), text_id(&id), &mut text);
            notes.write(&id, text);
        }
        if controls::icon(ui, Lucide::Paperclip, "Вложение").clicked() {
            notes.asked = Some(Asked::Attach { note: id.clone() });
        }
        if controls::icon(ui, Lucide::ClockArrowLeft, "Прежние версии заметки").clicked() {
            notes.asked = Some(Asked::History { note: Some(id.clone()) });
        }
        if !notes.confirm_delete {
            notes.confirm_delete = controls::icon(ui, Lucide::Trash, "Удалить").clicked();
        } else if controls::button(ui, Some(Lucide::Trash), "Точно удалить").clicked() {
            notes.delete(&id);
        } else if plain_button(ui, "Оставить") {
            notes.confirm_delete = false;
        }
    });
    ui.add_space(8.0);
    let Some(note) = notes.items().get(&id).cloned() else { return };
    // Текст начинается с этого же названия: второй раз его не показывают.
    if !notes.title_in_text {
        let title = ui.add(
            controls::bare(&mut notes.title_input)
                .id_salt(("note_title", &id))
                .hint_text(RichText::new("Название можно не писать").font(style::semibold(16.0)).color(style::TEXT_DIM))
                .font(style::semibold(16.0))
                .text_color(style::TEXT),
        );
        let shown = |note: &super::notes::Note| if note.untitled() { String::new() } else { note.title.clone() };
        if title.lost_focus() || !title.has_focus() && notes.title_input != shown(&note) {
            let title = notes.title_input.clone();
            notes.rename(&id, &title);
            notes.title_input = notes.get(&id).map(shown).unwrap_or_default();
        }
    }
    if !note.folder.is_empty() {
        ui.add(Label::new(RichText::new(&note.folder).font(style::regular(12.0)).color(style::TEXT_DIM)).truncate());
    }
    ui.add_space(8.0);
    egui::ScrollArea::vertical().id_salt(("note", &id)).auto_shrink([false, false]).show(ui, |ui| {
        let focus = std::mem::take(&mut notes.focus);
        let hint = "Просто пишите. Знак «@» выбирает отдел, процесс или показатель, «## » делает заголовок.";
        if let Some(text) = text_field(ui, state, notes, &id, &note.text, focus, hint) {
            notes.write(&id, text);
        }
        if orders_below {
            ui.add_space(24.0);
            orders_panel(ui, state, notes, &id);
        }
        let sources = notes.linked_from(&id);
        if !sources.is_empty() {
            ui.add_space(16.0);
            ui.label(RichText::new("Ссылаются сюда").font(style::semibold(12.0)).color(style::TEXT_MUTED));
        }
        for source in sources {
            let title = notes.get(&source).map(|note| note.name()).unwrap_or_default();
            if controls::link(ui, title).clicked() {
                notes.show(&source);
            }
        }
        ui.add_space(24.0);
    });
}

fn faint(ui: &mut Ui, text: impl Into<String>) {
    ui.add(Label::new(RichText::new(text).font(style::regular(12.0)).color(style::TEXT_MUTED)).wrap());
}

fn order_card(ui: &mut Ui, state: &SidebarState, notes: &mut Notes, id: &str, order: &Order) {
    let item = order.todo.as_ref().and_then(|todo| state.todo(todo)).map(|(_, item)| item);
    let stage = item.map(|item| state.stage(item));
    Frame::new().fill(style::INPUT_BG).stroke(Stroke::new(1.0, style::BORDER)).corner_radius(8.0).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        let target = state.catalog.get(&order.mark);
        ui.add(Label::new(RichText::new(target.map(|target| target.label()).unwrap_or_default()).font(style::medium(12.0)).color(style::TEXT_MUTED)).truncate());
        if order.text.is_empty() {
            faint(ui, "Напишите, что сделать");
        } else {
            ui.add(Label::new(RichText::new(&order.text).font(style::regular(14.0)).color(style::TEXT)).wrap());
        }
        if let Some(stage) = stage {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                let color = if stage == Stage::Waiting { style::LIVE_RED } else { style::TEXT_MUTED };
                style::paint_icon(ui, rect, stage.icon(), color);
                ui.label(RichText::new(stage.title()).font(style::regular(12.0)).color(if stage == Stage::Waiting { style::TEXT } else { style::TEXT_MUTED }));
            });
        }
        let todo = order.todo.clone().filter(|_| item.is_some());
        let waits = stage == Some(Stage::Waiting);
        let work = item.and_then(|item| item.work.clone());
        if todo.is_none() && order.text.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| match todo {
            None => {
                if plain_button(ui, "Передать Поли") {
                    notes.asked = Some(Asked::Send { note: id.to_owned(), only: Some(order.range.clone()) });
                }
            }
            Some(todo) => {
                if waits && main_button(ui, "Принять", true) {
                    notes.asked = Some(Asked::Accept(todo));
                }
                if let Some(work) = work.filter(|_| stage != Some(Stage::Done)) {
                    if plain_button(ui, if waits { "Вернуть" } else { "Открыть чат" }) {
                        notes.asked = Some(Asked::Work { link: work, answer: waits });
                    }
                }
            }
        });
    });
    ui.add_space(4.0);
}

/// Поручения заметки: кому, что и на каком шаге.
pub(super) fn orders_panel(ui: &mut Ui, state: &SidebarState, notes: &mut Notes, id: &str) {
    let Some(text) = notes.get(id).map(|note| note.text.clone()) else { return };
    let orders = note_orders::orders(&text, &state.catalog);
    let title = if orders.is_empty() { "Поручений пока нет".to_owned() } else { format!("Поручения из заметки: {}", orders.len()) };
    ui.label(RichText::new(title).font(style::semibold(14.0)).color(style::TEXT));
    ui.add_space(4.0);
    if orders.is_empty() {
        faint(ui, "Знак «@» отмечает отдел, процесс или показатель, и строка становится поручением.");
    }
    let new = orders.iter().filter(|order| order.todo.is_none() && !order.text.is_empty()).count();
    let sent = orders.iter().any(|order| order.todo.is_some());
    ui.add_space(4.0);
    if !text.trim().is_empty() {
        let label = match (new, sent) {
            (0, false) => "Передать Поли целиком".to_owned(),
            (0, true) => String::new(),
            (_, false) => "Передать Поли".to_owned(),
            (new, true) => format!("Передать Поли новые: {new}"),
        };
        if label.is_empty() {
            faint(ui, "Всё передано Поли. Можно дописывать заметку дальше.");
        } else if if new == 0 { plain_button(ui, &label) } else { main_button(ui, &label, true) } {
            notes.asked = Some(Asked::Send { note: id.to_owned(), only: None });
        }
        ui.add_space(8.0);
    }
    for order in &orders {
        ui.push_id(order.range.start, |ui| order_card(ui, state, notes, id, order));
    }
}

/// Рисует картинку из файла. `false` — её нет или она не читается: тогда видна обычная ссылка.
pub(super) fn draw_image(ui: &mut Ui, state: &mut SidebarState, path: Option<&Path>) -> bool {
    let Some(path) = path.and_then(Path::to_str) else { return false };
    let Ok((texture, size)) = state.image_cache.load(ui.ctx(), path, path) else { return false };
    let image = egui::Image::new((texture.id(), size)).max_width(ui.available_width().min(size.x)).max_height(420.0).corner_radius(4.0);
    let picture = ui.add(image.sense(Sense::click())).on_hover_text("Открыть").on_hover_cursor(CursorIcon::PointingHand);
    if picture.clicked() {
        state.follow = Some(Link::File(path.to_owned()));
    }
    ui.add_space(8.0);
    true
}

/// Часть экрана заданной ширины во всю высоту.
pub(super) fn part(ui: &mut Ui, rect: Rect, contents: impl FnOnce(&mut Ui)) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
        ui.set_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
        ui.set_width(rect.width());
        contents(ui);
    });
}

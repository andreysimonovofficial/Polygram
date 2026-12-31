//! Список заметок и открытая заметка: общие для вкладки узла и экрана «Заметки».

use std::path::Path;

use egui::{CornerRadius, CursorIcon, Label, Rect, RichText, Sense, Ui, Vec2};

use egui_lucide::Lucide;

use super::{
    catalog::TargetKind,
    markdown::Link,
    model::{user_display_name, AGENT_ROOT_ID, USER_ROOT_ID},
    note_editor,
    notes::{Asked, Note, Notes, NotesSection},
    state::SidebarState,
    style, text,
};
use crate::app::controls::{self, plain_button};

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
        let here = notes.get(&id).is_some_and(|note| note.owner == target_id);
        let mentioned = marks.iter().any(|mark| {
            notes
                .marked()
                .get(mark)
                .is_some_and(|ids| ids.contains(&id))
        });
        if notes.get(&id).is_none() || (!here && !mentioned) {
            notes.open = None;
        }
    }
    if wide || notes.open.is_none() {
        toolbar(ui, &mut notes, target_id);
        section_tabs(ui, &mut notes, target_id, &marks);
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
            ui.vertical(|ui| article(ui, state, &mut notes, None));
        });
    } else if notes.open.is_some() {
        article(ui, state, &mut notes, Some("Все заметки"));
    } else {
        list(ui, state, &mut notes, target_id, &marks);
    }
    state.notes = notes;
}

fn section_tabs(ui: &mut Ui, notes: &mut Notes, target_id: &str, marks: &[String]) {
    let own_count = notes
        .items()
        .values()
        .filter(|note| note.owner == target_id)
        .count();
    let mentions_count = notes
        .list_section(target_id, marks, NotesSection::Mentions)
        .len();
    let own_label = if own_count > 0 {
        format!("Заметки {own_count}")
    } else {
        "Заметки".to_owned()
    };
    let mentions_label = if mentions_count > 0 {
        format!("Упоминания {mentions_count}")
    } else {
        "Упоминания".to_owned()
    };
    ui.horizontal_wrapped(|ui| {
        if controls::tab(ui, &own_label, notes.section == NotesSection::Own) {
            notes.section = NotesSection::Own;
        }
        if controls::tab(ui, &mentions_label, notes.section == NotesSection::Mentions) {
            notes.section = NotesSection::Mentions;
        }
    });
    ui.add_space(8.0);
}

pub(super) fn notice(ui: &mut Ui, notes: &mut Notes) {
    if notes.notice.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(&notes.notice)
                .font(style::regular(12.0))
                .color(style::TEXT_SECONDARY),
        );
        if controls::low_button(ui, "Закрыть") {
            notes.notice.clear();
        }
    });
    ui.add_space(8.0);
}

/// Поиск, а рядом белый «+»: новая заметка.
pub(super) fn search_and_new(ui: &mut Ui, notes: &mut Notes, target_id: &str) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), controls::HEIGHT),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = controls::GAP;
            if controls::main_icon(ui, Lucide::Plus, "Новая заметка").clicked() {
                notes.section = NotesSection::Own;
                notes.new_note(target_id, "");
            }
            controls::search(ui, &mut notes.query, "Найти в заметках");
        },
    );
}

fn toolbar(ui: &mut Ui, notes: &mut Notes, target_id: &str) {
    search_and_new(ui, notes, target_id);
    ui.add_space(8.0);
}

/// Строка списка: название и подпись под ним.
pub(crate) fn row(ui: &mut Ui, height: f32, title: &str, below: &str, picked: bool) -> bool {
    let (rect, row) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    if picked || row.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            if picked {
                style::HOVER_BG
            } else {
                style::INPUT_BG
            },
        );
    }
    let inner = rect.shrink2(Vec2::new(8.0, 4.0));
    let (top, bottom) = if below.is_empty() {
        (inner, inner)
    } else {
        inner.split_top_bottom_at_fraction(0.55)
    };
    text::paint_single_line(ui, top, title, style::medium(14.0), style::TEXT);
    if !below.is_empty() {
        text::paint_single_line(ui, bottom, below, style::regular(12.0), style::TEXT_DIM);
    }
    let title = title.to_owned();
    row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
    row.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Заметка, которую переносят по списку.
struct Carried(String);

/// Куда опустили: какую заметку, у какой строки и ниже ли её середины.
pub(super) type Moved = Option<(String, String, bool)>;

/// Строка заметки в порядке человека: её берут мышью и ставят между другими.
#[allow(clippy::too_many_arguments)]
pub(super) fn own_row(
    ui: &mut Ui,
    height: f32,
    id: &str,
    title: &str,
    below: &str,
    picked: bool,
    movable: bool,
    moved: &mut Moved,
) -> bool {
    if !movable {
        return row(ui, height, title, below, picked);
    }
    let area = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), height));
    let grip = Rect::from_center_size(
        egui::pos2(area.left() + 9.0, area.center().y),
        Vec2::splat(14.0),
    );
    // Строка поверх берёт нажатие, а перенос достаётся этой области.
    let handle = ui.interact(area, ui.id().with(("note_row", id)), Sense::drag());
    let line = ui.scope_builder(
        egui::UiBuilder::new().max_rect(area.with_min_x(area.left() + 18.0)),
        |ui| row(ui, height, title, below, picked),
    );
    crate::app::icons::paint_lucide_image(ui, grip, Lucide::GripVertical, style::TEXT_DIM);
    if handle.dragged() {
        handle.dnd_set_drag_payload(Carried(id.to_owned()));
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let Some(at) = ui.ctx().pointer_interact_pos() {
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("carried_note"),
            ));
            painter.text(
                at + Vec2::new(14.0, 0.0),
                egui::Align2::LEFT_CENTER,
                title,
                style::medium(14.0),
                style::TEXT,
            );
        }
    }
    let lower = ui
        .ctx()
        .pointer_interact_pos()
        .is_some_and(|at| at.y > area.center().y);
    if handle
        .dnd_hover_payload::<Carried>()
        .is_some_and(|carried| carried.0 != id)
    {
        let y = if lower {
            area.bottom() + 2.0
        } else {
            area.top() - 2.0
        };
        ui.painter()
            .hline(area.x_range(), y, egui::Stroke::new(2.0, style::TEXT));
    }
    if let Some(carried) = handle.dnd_release_payload::<Carried>() {
        *moved = Some((carried.0.clone(), id.to_owned(), lower));
    }
    line.inner
}

pub(super) fn put_down(notes: &mut Notes, ids: &[String], moved: Moved) {
    let Some((id, there, lower)) = moved else {
        return;
    };
    if let Some(at) = ids
        .iter()
        .position(|other| *other == there)
        .filter(|_| id != there)
    {
        notes.put(&id, ids, at + usize::from(lower));
    }
}

/// У края списка он прокручивается сам, пока заметку держат.
pub(super) fn scroll_near_edge(ui: &mut Ui) {
    let Some(at) = ui
        .ctx()
        .pointer_interact_pos()
        .filter(|_| egui::DragAndDrop::has_payload_of_type::<Carried>(ui.ctx()))
    else {
        return;
    };
    let seen = ui.clip_rect();
    let speed = if at.y < seen.top() + 32.0 {
        8.0
    } else if at.y > seen.bottom() - 32.0 {
        -8.0
    } else {
        return;
    };
    ui.scroll_with_delta(Vec2::new(0.0, speed));
    ui.ctx().request_repaint();
}

/// Явная подпись владельца заметки: тип узла и его имя.
pub(super) fn owner_label(state: &SidebarState, owner_id: &str) -> (Lucide, String) {
    if let Some(target) = state.catalog.get(owner_id) {
        return match target.kind {
            TargetKind::Department => (
                target.icon,
                format!("Отдел «{}» (#{})", target.name, target.id),
            ),
            TargetKind::Process => (
                target.icon,
                format!("Процесс «{}» (#{})", target.name, target.id),
            ),
            TargetKind::Person if target.id == AGENT_ROOT_ID => {
                (target.icon, format!("Агент «{}»", target.name))
            }
            TargetKind::Person => (target.icon, format!("Пользователь «{}»", target.name)),
            TargetKind::Metric => (
                target.icon,
                format!("Показатель «{}» (#{})", target.name, target.id),
            ),
        };
    }
    match owner_id {
        USER_ROOT_ID => (
            Lucide::User,
            format!("Пользователь «{}»", user_display_name(&state.user_name)),
        ),
        AGENT_ROOT_ID => (Lucide::Bot, "Агент «Поли»".to_owned()),
        _ => (Lucide::FileText, format!("Узел #{owner_id}")),
    }
}

/// Чья заметка и в какой папке лежит; у заметки открытого узла имя узла не повторяется.
pub(super) fn place(state: &SidebarState, note: &Note, target_id: &str) -> String {
    let owner = (note.owner != target_id)
        .then(|| state.catalog.get(&note.owner))
        .flatten();
    let parts = [
        owner.map(|owner| owner.name.as_str()),
        note.folder.rsplit('/').next(),
    ]
    .into_iter()
    .flatten()
    .filter(|text| !text.is_empty());
    parts.collect::<Vec<_>>().join(" / ")
}

fn list(ui: &mut Ui, state: &SidebarState, notes: &mut Notes, target_id: &str, marks: &[String]) {
    let section = notes.section;
    let ids = notes.list_section(target_id, marks, section).to_vec();
    if ids.is_empty() {
        let hint = if !notes.query.trim().is_empty() {
            "Ничего не найдено"
        } else if section == NotesSection::Mentions {
            "Упоминаний пока нет"
        } else {
            "Заметок пока нет"
        };
        ui.label(
            RichText::new(hint)
                .font(style::regular(12.0))
                .color(style::TEXT_DIM),
        );
        return;
    }
    ui.spacing_mut().item_spacing.y = 4.0;
    let (mut opened, mut moved) = (None, None);
    let movable = notes.movable_in_section();
    egui::ScrollArea::vertical()
        .id_salt(("notes_list", target_id, section == NotesSection::Mentions))
        .auto_shrink([false, false])
        .show_rows(ui, ROW, ids.len(), |ui, range| {
            for id in &ids[range] {
                let Some(note) = notes.get(id) else { continue };
                let picked = notes.open.as_ref() == Some(id);
                let below = if section == NotesSection::Mentions && note.owner != target_id {
                    owner_label(state, &note.owner).1
                } else {
                    place(state, note, target_id)
                };
                if own_row(
                    ui,
                    ROW,
                    id,
                    &note.name(),
                    &below,
                    picked,
                    movable,
                    &mut moved,
                ) {
                    opened = Some(id.clone());
                }
            }
            scroll_near_edge(ui);
        });
    put_down(notes, &ids, moved);
    if let Some(id) = opened {
        notes.show(&id);
    }
}

fn text_id(note: &str) -> egui::Id {
    egui::Id::new(("note_text", note))
}

/// Поле с текстом заметки. Возвращает новый текст, если его изменили.
pub(super) fn text_field(
    ui: &mut Ui,
    state: &mut SidebarState,
    notes: &mut Notes,
    id: &str,
    now: &str,
    focus: bool,
    hint: &str,
) -> Option<String> {
    let field = text_id(id);
    if focus {
        note_editor::focus_end(ui.ctx(), field, now);
    }
    let mut text = now.to_owned();
    let ctx = ui.ctx().clone();
    let mut pasted = false;
    if let Some(picture) = note_editor::pasted_image(&ctx, field) {
        match notes.paste_image(&picture) {
            Ok(line) => note_editor::insert_line(&ctx, field, &mut text, &line),
            Err(error) => notes.notice = error,
        }
        pasted = text != now;
    }
    let catalog = state.catalog.clone();
    let mut missing = Vec::new();
    let mut picture = |name: &str| {
        let path = notes.file(name);
        if path.is_none() {
            missing.push(name.to_owned());
        }
        note_editor::load(&ctx, state, path)
    };
    let output = note_editor::show(ui, field, &mut text, 14.0, hint, &mut picture, &catalog);
    missing.iter().for_each(|name| notes.want(name));
    if ctx.memory(|memory| memory.has_focus(field)) {
        notes.writing_now = Some(id.to_owned());
    }
    if let Some(link) = output.link {
        notes.asked = Some(Asked::Follow {
            link,
            note: Some(id.to_owned()),
        });
    }
    if let Some(mark) = output.mention {
        notes.asked = Some(Asked::Mark(mark));
    }
    (output.changed || pasted).then_some(text)
}

/// Открытая заметка. `back` — подпись кнопки возврата к списку, когда он не виден рядом.
pub(super) fn article(
    ui: &mut Ui,
    state: &mut SidebarState,
    notes: &mut Notes,
    back: Option<&str>,
) {
    let Some((id, note)) = notes
        .open
        .clone()
        .and_then(|id| Some((id.clone(), notes.items().get(&id)?.clone())))
    else {
        ui.label(
            RichText::new("Выберите заметку слева")
                .font(style::regular(12.0))
                .color(style::TEXT_DIM),
        );
        return;
    };
    ui.horizontal_wrapped(|ui| {
        if back.is_some_and(|label| controls::button(ui, Some(Lucide::ArrowLeft), label).clicked())
        {
            notes.open = None;
        }
        if controls::icon(
            ui,
            Lucide::AtSign,
            "Поставить дату или отметить отдел, процесс, показатель. То же самое делает знак «@»",
        )
        .clicked()
        {
            let mut text = note.text.clone();
            note_editor::begin_mention(ui.ctx(), text_id(&id), &mut text);
            notes.write(&id, text);
        }
        if controls::icon(ui, Lucide::Paperclip, "Вложение").clicked() {
            notes.asked = Some(Asked::Attach { note: id.clone() });
        }
        if controls::icon(ui, Lucide::ClockArrowLeft, "Прежние версии заметки").clicked()
        {
            notes.asked = Some(Asked::History {
                note: Some(id.clone()),
            });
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
    let Some(note) = notes.items().get(&id).cloned() else {
        return;
    };
    // Текст начинается с этого же названия: второй раз его не показывают.
    if !notes.title_in_text {
        let title = ui.add(
            controls::bare(&mut notes.title_input)
                .id_salt(("note_title", &id))
                .hint_text(
                    RichText::new("Название можно не писать")
                        .font(style::semibold(16.0))
                        .color(style::TEXT_DIM),
                )
                .font(style::semibold(16.0))
                .text_color(style::TEXT),
        );
        let shown = |note: &Note| {
            if note.untitled() {
                String::new()
            } else {
                note.title.clone()
            }
        };
        if title.lost_focus() || !title.has_focus() && notes.title_input != shown(&note) {
            let title = notes.title_input.clone();
            notes.rename(&id, &title);
            notes.title_input = notes.get(&id).map(shown).unwrap_or_default();
        }
    }
    let (owner_icon, owner_text) = owner_label(state, &note.owner);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        crate::app::icons::paint_lucide_image(ui, icon_rect, owner_icon, style::TEXT_MUTED);
        ui.label(
            RichText::new(&owner_text)
                .font(style::regular(12.0))
                .color(style::TEXT_MUTED),
        );
        if !note.folder.is_empty() {
            ui.label(
                RichText::new(format!("/ {}", note.folder))
                    .font(style::regular(12.0))
                    .color(style::TEXT_DIM),
            );
        }
    });
    ui.add_space(8.0);
    egui::ScrollArea::vertical().id_salt(("note", &id)).auto_shrink([false, false]).show(ui, |ui| {
        // Левый отступ внутри области прокрутки оставляет место для ручек перетаскивания пунктов списка.
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 18,
                top: 0,
                right: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                let focus = std::mem::take(&mut notes.focus);
                let hint = "Просто пишите. Знак «@» ставит дату или выбирает отдел, процесс, показатель, «## » делает заголовок.";
                if let Some(text) = text_field(ui, state, notes, &id, &note.text, focus, hint) {
                    notes.write(&id, text);
                }
            });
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

/// Рисует картинку из файла. `false` — её нет или она не читается: тогда видна обычная ссылка.
pub(super) fn draw_image(ui: &mut Ui, state: &mut SidebarState, path: Option<&Path>) -> bool {
    let Some(path) = path.and_then(Path::to_str) else {
        return false;
    };
    let Ok((texture, size)) = state.image_cache.load(ui.ctx(), path, path) else {
        return false;
    };
    let image = egui::Image::new((texture.id(), size))
        .max_width(ui.available_width().min(size.x))
        .max_height(420.0)
        .corner_radius(4.0);
    let picture = ui
        .add(image.sense(Sense::click()))
        .on_hover_text("Открыть")
        .on_hover_cursor(CursorIcon::PointingHand);
    if picture.clicked() {
        state.follow = Some(Link::File(path.to_owned()));
    }
    ui.add_space(8.0);
    true
}

/// Часть экрана заданной ширины во всю высоту.
pub(super) fn part(ui: &mut Ui, rect: Rect, contents: impl FnOnce(&mut Ui)) {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
            ui.set_width(rect.width());
            contents(ui);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Снимок по Ctrl+V встаёт у курсора, лежит файлом рядом с картой и не удваивается следующим кадром.
    #[test]
    fn a_screenshot_is_pasted_where_the_cursor_is() {
        let root = std::env::temp_dir().join(crate::app::id::unique_id("note_paste"));
        let mut notes = Notes::default();
        notes.files.clone_from(&root);
        let mut state = SidebarState::default();
        let ctx = egui::Context::default();
        polygram_canvas::register_inter_fonts(&ctx);
        let mut text = "Идея".to_owned();
        let mut frame = |text: &mut String, focus: bool, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(900.0, 700.0),
                )),
                events,
                ..Default::default()
            };
            let mut drawn = ctx.run_ui(input, |ui| {
                if let Some(new) = text_field(ui, &mut state, &mut notes, "note", text, focus, "") {
                    *text = new;
                }
            });
            drawn.textures_delta.clear();
        };
        let picture = std::sync::Arc::new(egui::ColorImage::filled([4, 3], egui::Color32::RED));
        frame(
            &mut text,
            false,
            vec![egui::Event::PasteImage(std::sync::Arc::clone(&picture))],
        );
        assert_eq!(text, "Идея", "курсора в заметке нет");
        for _ in 0..2 {
            frame(&mut text, true, Vec::new());
        }
        frame(&mut text, false, Vec::new());
        frame(&mut text, false, vec![egui::Event::PasteImage(picture)]);
        frame(
            &mut text,
            false,
            vec![egui::Event::Text("дальше".to_owned())],
        );
        let lines: Vec<&str> = text.lines().collect();
        assert!(
            lines.len() == 3
                && lines[0] == "Идея"
                && lines[1].starts_with("![[Снимок ")
                && lines[2] == "дальше",
            "{text}"
        );
        let name = lines[1].trim_start_matches("![[").trim_end_matches("]]");
        assert_eq!(image::image_dimensions(root.join(name)).unwrap(), (4, 3));
        std::fs::remove_dir_all(root).unwrap();
    }
}

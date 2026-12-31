//! Редактор заметки: Markdown виден готовым прямо при наборе, меню по правой кнопке.

use std::{cell::RefCell, ops::Range, path::PathBuf, sync::Arc};

use egui::{
    text::{CCursor, CCursorRange, LayoutJob},
    text_edit::TextEditState,
    Align, Color32, CornerRadius, CursorIcon, Event, FontId, Frame, Id, Key, Modifiers, Pos2, Rect,
    Sense, Stroke, StrokeKind, TextBuffer, TextFormat, Ui, Vec2,
};
use egui_lucide::Lucide;

use super::{
    catalog::Catalog,
    markdown::Link,
    note_dates, note_mention,
    note_text::{self, Block, Insert, Line, Look, Paragraph, Role},
    style,
};
use crate::app::design::context_menu_item;

mod look;
pub(super) use look::*;
mod menu;
use menu::*;

const LINE_HEIGHT: f32 = 1.6;
/// Скрытые знаки остаются в тексте, но места почти не занимают.
const HIDDEN: f32 = 0.5;
const PICTURE: f32 = 420.0;

pub(super) type Picture = Option<(egui::TextureId, Vec2)>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Command {
    Mention,
    Wrap(&'static str),
    Clear,
    Paragraph(Paragraph),
    Insert(Insert),
    Cut,
    Copy,
    Paste,
    SelectAll,
}

type Item = (&'static str, Lucide, Command);

const FORMAT: [Item; 8] = [
    ("Жирный", Lucide::Bold, Command::Wrap("**")),
    ("Курсив", Lucide::Italic, Command::Wrap("*")),
    ("Зачёркнутый", Lucide::Strikethrough, Command::Wrap("~~")),
    ("Выделение", Lucide::Highlighter, Command::Wrap("==")),
    ("Код", Lucide::Code, Command::Wrap("`")),
    ("Формула", Lucide::Sigma, Command::Wrap("$")),
    ("Комментарий", Lucide::MessageSquareOff, Command::Wrap("%%")),
    (
        "Очистить форматирование",
        Lucide::RemoveFormatting,
        Command::Clear,
    ),
];
const PARAGRAPH: [Item; 8] = [
    (
        "Маркированный список",
        Lucide::List,
        Command::Paragraph(Paragraph::Bullet),
    ),
    (
        "Нумерованный список",
        Lucide::ListOrdered,
        Command::Paragraph(Paragraph::Number),
    ),
    (
        "Список задач",
        Lucide::ListTodo,
        Command::Paragraph(Paragraph::Task),
    ),
    (
        "Заголовок 1",
        Lucide::Heading1,
        Command::Paragraph(Paragraph::Heading(1)),
    ),
    (
        "Заголовок 2",
        Lucide::Heading2,
        Command::Paragraph(Paragraph::Heading(2)),
    ),
    (
        "Заголовок 3",
        Lucide::Heading3,
        Command::Paragraph(Paragraph::Heading(3)),
    ),
    (
        "Обычный текст",
        Lucide::Type,
        Command::Paragraph(Paragraph::Plain),
    ),
    (
        "Цитата",
        Lucide::TextQuote,
        Command::Paragraph(Paragraph::Quote),
    ),
];
const INSERT: [Item; 6] = [
    (
        "Сноска",
        Lucide::Superscript,
        Command::Insert(Insert::Footnote),
    ),
    ("Таблица", Lucide::Table, Command::Insert(Insert::Table)),
    (
        "Выноска",
        Lucide::MessageSquareQuote,
        Command::Insert(Insert::Callout),
    ),
    (
        "Горизонтальная линия",
        Lucide::Minus,
        Command::Insert(Insert::Rule),
    ),
    (
        "Блок кода",
        Lucide::SquareCode,
        Command::Insert(Insert::Code),
    ),
    ("Блок формулы", Lucide::Sigma, Command::Insert(Insert::Math)),
];
const GROUPS: [(&str, Lucide, &[Item]); 3] = [
    ("Форматирование", Lucide::Type, &FORMAT),
    ("Абзац", Lucide::Pilcrow, &PARAGRAPH),
    ("Вставка", Lucide::Plus, &INSERT),
];
const MENTION: &str = "Поставить дату, отметить отдел, процесс, показатель";
const PLAIN: [Item; 4] = [
    ("Вырезать", Lucide::Scissors, Command::Cut),
    ("Копировать", Lucide::Copy, Command::Copy),
    ("Вставить", Lucide::ClipboardPaste, Command::Paste),
    ("Выделить всё", Lucide::SquareDashed, Command::SelectAll),
];

#[derive(Clone)]
struct Menu {
    pos: Pos2,
    group: Option<usize>,
    selection: Range<usize>,
}

#[derive(Default)]
pub(super) struct Output {
    pub changed: bool,
    pub link: Option<Link>,
    /// Нажатая отметка узла или показателя.
    pub mention: Option<String>,
}

fn byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(at, _)| at)
}

fn cursor(text: &str, at: usize) -> CCursor {
    CCursor::new(text[..at].chars().count())
}

fn selection(ctx: &egui::Context, id: Id, text: &str) -> Option<Range<usize>> {
    let range = TextEditState::load(ctx, id)?
        .cursor
        .char_range()?
        .as_sorted_char_range();
    let (start, end) = (byte(text, range.start.0), byte(text, range.end.0));
    Some(start..end.max(start))
}

fn select(ctx: &egui::Context, id: Id, text: &str, range: &Range<usize>) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        cursor(text, range.start),
        cursor(text, range.end),
    )));
    state.store(ctx, id);
}

/// Ставит курсор в конец заметки.
pub(super) fn focus_end(ctx: &egui::Context, id: Id, text: &str) {
    select(ctx, id, text, &(text.len()..text.len()));
    focus_later(ctx, id);
}

/// Кнопка рисуется раньше текста: нажатие мимо текста в том же кадре отняло бы у него курсор.
fn focus_later(ctx: &egui::Context, id: Id) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| data.insert_temp(id.with("focus"), frame));
    ctx.request_repaint();
}

/// Картинка, вставленная через Ctrl+V. Событие забирается: повторный проход кадра её не удвоит.
pub(super) fn pasted_image(ctx: &egui::Context, id: Id) -> Option<Arc<egui::ColorImage>> {
    if !ctx.memory(|memory| memory.has_focus(id)) {
        return None;
    }
    ctx.input_mut(|input| {
        let at = input
            .events
            .iter()
            .position(|event| matches!(event, Event::PasteImage(_)))?;
        let Event::PasteImage(picture) = input.events.remove(at) else {
            return None;
        };
        Some(picture)
    })
}

/// Ставит отдельную строку вместо выделения; курсор остаётся на следующей.
pub(super) fn insert_line(ctx: &egui::Context, id: Id, text: &mut String, line: &str) {
    let range = selection(ctx, id, text).unwrap_or(text.len()..text.len());
    let before = if range.start == 0 || text[..range.start].ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let after = if text[range.end..].starts_with('\n') {
        ""
    } else {
        "\n"
    };
    text.replace_range(range.clone(), &format!("{before}{line}{after}"));
    let at = range.start + before.len() + line.len() + 1;
    select(ctx, id, text, &(at..at));
}

/// Кнопка «Отметить»: ставит «@» у курсора, и список открывается сам.
pub(super) fn begin_mention(ctx: &egui::Context, id: Id, text: &mut String) {
    let at = selection(ctx, id, text).map_or(text.len(), |range| range.end);
    let at = note_mention::begin(text, at);
    select(ctx, id, text, &(at..at));
    focus_later(ctx, id);
}

/// Пункт списка, который сейчас перетаскивают внутри заметки.
#[derive(Clone, Debug, Eq, PartialEq)]
struct CarriedListLine {
    field: Id,
    line: usize,
}

/// Автозакрытие скобок, кавычек и `` ` `` при вводе одного символа.
fn auto_pair_event(ui: &Ui, text: &mut String, range: &Range<usize>) -> Option<Range<usize>> {
    let (event_index, ch) = ui.input(|input| {
        if input.events.iter().any(|event| matches!(event, Event::Paste(_))) {
            return None;
        }
        let mut found = None;
        for (index, event) in input.events.iter().enumerate() {
            if let Event::Text(piece) = event {
                if found.is_some() {
                    return None;
                }
                let mut chars = piece.chars();
                let ch = chars.next()?;
                if chars.next().is_some() {
                    return None;
                }
                found = Some((index, ch));
            }
        }
        found
    })?;
    let new = note_text::auto_pair(text, range, ch)?;
    ui.input_mut(|input| {
        if event_index < input.events.len() {
            input.events.remove(event_index);
        }
    });
    Some(new)
}

/// Клавиши, у которых в заметке своё действие.
fn keys(ui: &Ui, text: &mut String, range: &Range<usize>) -> Option<Range<usize>> {
    let events = ui.input(|input| {
        input
            .events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    Event::Text(_) | Event::Paste(_) | Event::Key { pressed: true, .. }
                )
            })
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
    });
    // Несколько нажатий за один кадр обрабатываются по порядку обычным полем.
    let [Event::Key { key, modifiers, .. }] = events.as_slice() else {
        return None;
    };
    let new = match (key, *modifiers) {
        (Key::Enter, Modifiers::NONE) => note_text::enter(text, range),
        (Key::Backspace, Modifiers::NONE) => note_text::backspace(text, range),
        (Key::Delete, Modifiers::NONE) => note_text::delete(text, range),
        (Key::Tab, Modifiers::NONE) => note_text::indent(text, range, false),
        (Key::Tab, Modifiers::SHIFT) => note_text::indent(text, range, true),
        (Key::B, modifiers) if modifiers.command_only() => {
            Some(note_text::toggle(text, range.clone(), "**"))
        }
        (Key::I, modifiers) if modifiers.command_only() => {
            Some(note_text::toggle(text, range.clone(), "*"))
        }
        _ => None,
    }?;
    let (key, modifiers) = (*key, *modifiers);
    ui.input_mut(|input| input.consume_key(modifiers, key));
    Some(new)
}

pub(super) fn show(
    ui: &mut Ui,
    id: Id,
    text: &mut String,
    size: f32,
    hint: &str,
    find: &mut dyn FnMut(&str) -> Picture,
    catalog: &Catalog,
) -> Output {
    let mut result = Output::default();
    let ctx = ui.ctx().clone();
    let menu_id = id.with("menu");
    let mut menu = ctx.data(|data| data.get_temp::<Menu>(menu_id));
    let asked = id.with("focus");
    if ctx
        .data(|data| data.get_temp::<u64>(asked))
        .is_some_and(|frame| frame < ctx.cumulative_frame_nr())
    {
        ctx.data_mut(|data| data.remove::<u64>(asked));
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
    let focused = ctx.memory(|memory| memory.has_focus(id));
    if focused && menu.is_none() {
        if let Some(range) = selection(&ctx, id, text) {
            let named = note_mention::keys(ui, id, text, &range, catalog).map(|at| at..at);
            if let Some(new) = named
                .or_else(|| auto_pair_event(ui, text, &range))
                .or_else(|| keys(ui, text, &range))
            {
                select(&ctx, id, text, &new);
                result.changed = true;
            }
        }
    }
    let before = selection(&ctx, id, text);
    let lines = RefCell::new((text.clone(), note_text::parse(text)));
    let around = |lines: &[Line], range: &Range<usize>| {
        note_text::line_at(lines, range.start)..note_text::line_at(lines, range.end) + 1
    };
    let active = before
        .as_ref()
        .filter(|_| focused || menu.is_some())
        .map(|range| around(&lines.borrow().1, range));
    let pictures: std::collections::HashMap<String, Picture> = lines
        .borrow()
        .1
        .iter()
        .filter_map(|line| {
            if let Block::Image(name) = &line.block {
                Some((name.clone(), find(name)))
            } else {
                None
            }
        })
        .collect();
    let picture = |name: &str| pictures.get(name).copied().flatten();
    let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, width: f32| {
        // Поле само меняет текст внутри кадра и просит разложить уже новый.
        let mut known = lines.borrow_mut();
        if known.0 != buffer.as_str() {
            *known = (
                buffer.as_str().to_owned(),
                note_text::parse(buffer.as_str()),
            );
        }
        let job = layout(&known.0, &known.1, active.as_ref(), size, width, &picture);
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let output = crate::app::controls::bare_area(text)
        .id(id)
        .hint_text(
            egui::RichText::new(hint)
                .font(style::regular(size))
                .color(style::TEXT_DIM),
        )
        .font(style::regular(size))
        .desired_rows(12)
        .lock_focus(true)
        .layouter(&mut layouter)
        .show(ui);
    let response = output.response.response.clone();
    let (galley, origin) = (Arc::clone(&output.galley), output.galley_pos);
    result.changed |= response.changed();
    let known = lines.into_inner().1;

    let after = selection(&ctx, id, text);
    if let Some(range) = after.clone().filter(Range::is_empty) {
        if response.changed() {
            if let Some(at) = note_text::typed(text, range.start) {
                select(&ctx, id, text, &(at..at));
                ctx.request_repaint();
            }
        } else if focused {
            let from = before.as_ref().map_or(range.start, |before| before.start);
            let at = note_text::settle(&known, range.start, from);
            if at != range.start {
                select(&ctx, id, text, &(at..at));
                ctx.request_repaint();
            }
        }
    }
    if result.changed && known.last().is_none_or(|line| line.range.end != text.len()) {
        // Текст изменился после раскладки: значки нарисует следующий кадр.
        return result;
    }

    // Номер буквы для каждой строки: раскладка считает буквы, а не байты.
    let mut starts = Vec::with_capacity(known.len());
    let mut count = 0;
    for line in &known {
        starts.push(count);
        count += text[line.range.clone()].chars().count() + 1;
    }
    let place = |index: usize| {
        galley
            .pos_from_cursor(CCursor::new(index))
            .translate(origin.to_vec2())
    };
    let clip = ui.clip_rect();
    let painter = ui.painter().clone();
    let (left, right) = (origin.x, origin.x + response.rect.width());
    let mut checked = None;
    let mut moved_line: Option<(usize, usize, bool)> = None;
    let dragging_here = egui::DragAndDrop::payload::<CarriedListLine>(&ctx)
        .is_some_and(|carried| carried.field == id);
    let pointer_now = ctx.pointer_interact_pos();
    for (index, line) in known.iter().enumerate() {
        for piece in line.pieces.iter().filter(|piece| date_mark(&piece.role)) {
            let sign = starts[index] + text[line.range.start..piece.range.start].chars().count();
            let (at, next) = (place(sign), place(sign + 1));
            if clip.intersects(at) {
                style::paint_icon(
                    ui,
                    Rect::from_center_size(
                        egui::pos2((at.left() + next.left()) / 2.0 - 1.0, at.center().y),
                        Vec2::splat(size * 0.85),
                    ),
                    "calendar",
                    style::TEXT,
                );
            }
        }
        if note_text::is_list_block(&line.block) && origin.x - clip.left() >= 14.0 {
            let first_row = place(starts[index]);
            let last_row = place(starts[index] + text[line.range.clone()].chars().count());
            let row_rect = Rect::from_min_max(
                egui::pos2(left, first_row.top()),
                egui::pos2(right, last_row.bottom().max(first_row.bottom())),
            );
            if clip.intersects(row_rect) {
                let grip_rect = Rect::from_center_size(
                    egui::pos2(origin.x - 10.0, first_row.center().y),
                    Vec2::new(14.0, first_row.height().max(size * 1.3)),
                );
                let handle = ui.interact(
                    grip_rect,
                    id.with(("list_drag", index)),
                    Sense::drag(),
                );
                let hovered = handle.hovered()
                    || pointer_now.is_some_and(|pos| {
                        row_rect.with_min_x(grip_rect.left()).contains(pos)
                    });
                let grip_color = if handle.dragged() || hovered {
                    style::TEXT_SECONDARY
                } else {
                    style::TEXT_DIM.gamma_multiply(0.55)
                };
                crate::app::icons::paint_lucide_image(
                    ui,
                    Rect::from_center_size(grip_rect.center(), Vec2::splat(12.0)),
                    Lucide::GripVertical,
                    grip_color,
                );
                if handle.hovered() && !handle.dragged() {
                    ctx.set_cursor_icon(CursorIcon::Grab);
                }
                if handle.dragged() {
                    handle.dnd_set_drag_payload(CarriedListLine {
                        field: id,
                        line: index,
                    });
                    ctx.set_cursor_icon(CursorIcon::Grabbing);
                    if let Some(at) = pointer_now {
                        let preview = text[line.range.clone()].trim().to_owned();
                        let layer = ctx.layer_painter(egui::LayerId::new(
                            egui::Order::Tooltip,
                            egui::Id::new("carried_list_line"),
                        ));
                        layer.text(
                            at + Vec2::new(14.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            preview,
                            style::regular(size),
                            style::TEXT,
                        );
                    }
                }
                if dragging_here {
                    let drop_zone = row_rect.with_min_x(grip_rect.left());
                    let target_resp = ui.interact(
                        drop_zone,
                        id.with(("list_drop", index)),
                        Sense::hover(),
                    );
                    let lower = pointer_now.is_some_and(|at| at.y > row_rect.center().y);
                    if target_resp
                        .dnd_hover_payload::<CarriedListLine>()
                        .is_some_and(|carried| carried.field == id && carried.line != index)
                    {
                        let y = if lower {
                            row_rect.bottom() + 1.0
                        } else {
                            row_rect.top() - 1.0
                        };
                        painter.hline(
                            grip_rect.left()..=row_rect.right(),
                            y,
                            Stroke::new(2.0, style::TEXT),
                        );
                    }
                    if let Some(carried) = target_resp.dnd_release_payload::<CarriedListLine>() {
                        if carried.field == id && carried.line != index {
                            moved_line = Some((carried.line, index, lower));
                        }
                    }
                }
            }
        }
        if matches!(
            line.block,
            Block::Text | Block::Heading(_) | Block::Number | Block::Table
        ) {
            continue;
        }
        let first = place(starts[index]);
        if first.top() > clip.bottom() {
            break;
        }
        let shown = active
            .as_ref()
            .is_some_and(|active| active.contains(&index));
        let indent = |lead: &Range<usize>| {
            let blank = text[lead.clone()]
                .chars()
                .take_while(|sign| sign.is_whitespace())
                .count();
            place(starts[index] + blank)
        };
        match (&line.block, line.lead()) {
            (Block::Bullet, Some(lead)) => {
                let at = indent(&lead);
                painter.circle_filled(
                    egui::pos2(at.left() + size * 0.3, at.center().y),
                    size * 0.17,
                    style::TEXT_MUTED,
                );
            }
            (Block::Task(done), Some(lead)) => {
                let at = indent(&lead);
                let side = (size * 0.95).round();
                let rect = Rect::from_center_size(
                    egui::pos2(at.left() + side / 2.0 + 1.0, at.center().y),
                    Vec2::splat(side),
                );
                if *done {
                    painter.rect_filled(rect, CornerRadius::same(4), style::TEXT);
                    style::paint_icon(
                        ui,
                        rect.shrink(1.5),
                        "check",
                        Color32::from_rgb(0x11, 0x11, 0x11),
                    );
                } else {
                    painter.rect_stroke(
                        rect,
                        CornerRadius::same(4),
                        Stroke::new(1.0, style::TEXT_MUTED),
                        StrokeKind::Inside,
                    );
                }
                let press = ui
                    .interact(rect.expand(3.0), id.with(("check", index)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                press.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::CheckBox,
                        true,
                        *done,
                        text[lead.end..line.range.end].to_owned(),
                    )
                });
                if press.clicked() {
                    checked = Some(index);
                }
            }
            (Block::Quote, _) => {
                let last = place(starts[index] + text[line.range.clone()].chars().count());
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(left, first.top()),
                        egui::pos2(left + 3.0, last.bottom()),
                    ),
                    CornerRadius::ZERO,
                    style::BORDER_FOCUS,
                );
            }
            (Block::Rule, _) if !shown => {
                painter.hline(
                    left..=right,
                    first.center().y,
                    Stroke::new(1.0, style::BORDER_HOVER),
                );
            }
            (Block::Image(name), _) if !shown => {
                if let Some((texture, picture)) = picture(name) {
                    let rect = Rect::from_min_size(
                        egui::pos2(left, first.center().y - fit(picture, right - left).y / 2.0),
                        fit(picture, right - left),
                    );
                    egui::Image::new((texture, picture))
                        .corner_radius(4.0)
                        .paint_at(ui, rect);
                }
            }
            _ => {}
        }
    }

    // Нажатие на ссылку открывает её; в строке, которую правят, для этого нужен Ctrl.
    let pointer = response.interact_pointer_pos().or(response.hover_pos());
    // Само нажатие ставит курсор в строку, поэтому важно, какой она была до него.
    let press_id = id.with("press");
    if ctx.input(|input| input.pointer.any_pressed()) {
        ctx.data_mut(|data| data.insert_temp(press_id, active.clone()));
    }
    let edited = if response.clicked() {
        ctx.data(|data| data.get_temp::<Option<Range<usize>>>(press_id))
            .flatten()
    } else {
        active.clone()
    };
    let pressed = pointer.and_then(|pointer| {
        let index = galley.cursor_from_pos(pointer - origin).index.0;
        let at = byte(text, index);
        let number = note_text::line_at(&known, at);
        let line = known.get(number)?;
        let open = !edited
            .as_ref()
            .is_some_and(|edited| edited.contains(&number))
            || ctx.input(|input| input.modifiers.command);
        let piece = line.pieces.iter().find(|piece| {
            piece.range.start <= at
                && at <= piece.range.end
                && matches!(piece.role, Role::Link(_) | Role::Mention(_))
        })?;
        let (from, to) = (
            cursor(text, piece.range.start),
            cursor(text, piece.range.end),
        );
        let (from, to) = (galley.pos_from_cursor(from), galley.pos_from_cursor(to));
        let local = pointer - origin;
        // Пустое место справа от строки — не ссылка.
        let inside = local.y >= from.top()
            && local.y <= to.bottom()
            && (from.top() != to.top() || (from.left()..=to.right()).contains(&local.x));
        (inside && (open || matches!(piece.role, Role::Mention(_))))
            .then(|| (piece.role.clone(), line, at))
    });
    let pressed = pressed.map(|(role, line, at)| {
        (
            role,
            note_text::atoms(line)
                .into_iter()
                .find(|atom| atom.start <= at && at <= atom.end)
                .map_or(at, |atom| atom.start),
        )
    });
    if let Some(start) = note_dates::opened(&ctx, id).filter(|start| text.is_char_boundary(*start))
    {
        let chip = place(text[..start].chars().count());
        if note_dates::show(ui, id, text, chip, chrono::Local::now().date_naive()) {
            select(&ctx, id, text, &(start..start));
            result.changed = true;
            return result;
        }
    }
    if menu.is_none() {
        let caret = after.as_ref().map_or(Rect::NOTHING, |range| {
            place(text[..range.start].chars().count())
        });
        if let Some(at) = note_mention::show(
            ui,
            id,
            text,
            after.as_ref(),
            response.has_focus(),
            caret,
            catalog,
        ) {
            select(&ctx, id, text, &(at..at));
            ctx.memory_mut(|memory| memory.request_focus(id));
            result.changed = true;
            return result;
        }
    }

    if let Some((role, start)) = pressed {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
        let target = match &role {
            Role::Link(Link::Url(target) | Link::File(target) | Link::Note(target)) => {
                target.clone()
            }
            _ => String::new(),
        };
        // Подпись может скрывать другой адрес, поэтому он виден до нажатия.
        let response = if target.is_empty() || menu.is_some() {
            response.clone()
        } else {
            response.clone().on_hover_text(target)
        };
        if response.clicked() {
            match role {
                Role::Link(link) => result.link = Some(link),
                Role::Mention(mark) if note_dates::of_mark(&mark).is_some() => {
                    note_dates::open(&ctx, id, start)
                }
                Role::Mention(id) => result.mention = Some(id),
                _ => {}
            }
        }
    }
    if let Some(index) = checked {
        note_text::check(text, &known[index]);
        result.changed = true;
    }
    if let Some((from, to, lower)) = moved_line {
        if note_text::move_list_line(text, from, to, lower) {
            if let Some(range) = selection(&ctx, id, text) {
                let end = range.end.min(text.len());
                let start = range.start.min(end);
                select(&ctx, id, text, &(start..end));
            }
            result.changed = true;
        }
    }

    if response.secondary_clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let at = byte(text, galley.cursor_from_pos(pos - origin).index.0);
            let kept =
                before.filter(|range| !range.is_empty() && range.start <= at && at <= range.end);
            let selection = kept.unwrap_or(at..at);
            select(&ctx, id, text, &selection);
            response.request_focus();
            menu = Some(Menu {
                pos,
                group: None,
                selection,
            });
        }
    } else if let Some(open) = &mut menu {
        let (command, close) = render_menu(ui, menu_id, open);
        if let Some(command) = command {
            result.changed |= run(&ctx, id, text, open.selection.clone(), command);
        }
        if command.is_some() || close {
            menu = None;
            ctx.memory_mut(|memory| memory.request_focus(id));
        }
    }
    ctx.data_mut(|data| match menu {
        Some(menu) => {
            data.insert_temp(menu_id, menu);
        }
        None => {
            data.remove::<Menu>(menu_id);
        }
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sidebar::catalog::Catalog;

    struct Page {
        ctx: egui::Context,
        text: String,
        output: Output,
        found: Vec<String>,
    }

    impl Page {
        fn new(text: &str) -> Self {
            let ctx = egui::Context::default();
            polygram_canvas::register_inter_fonts(&ctx);
            let mut page = Self {
                ctx,
                text: text.to_owned(),
                output: Output::default(),
                found: Vec::new(),
            };
            page.frame(Vec::new());
            focus_end(&page.ctx.clone(), Id::new("note"), &page.text.clone());
            page.frame(Vec::new());
            page
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
                events,
                ..Default::default()
            };
            let (text, output, found) = (&mut self.text, &mut self.output, &mut self.found);
            let mut full = self.ctx.run_ui(input, |ui| {
                *output = show(
                    ui,
                    Id::new("note"),
                    text,
                    14.0,
                    "",
                    &mut |_| None,
                    &Catalog::default(),
                );
            });
            found.clear();
            for shape in &full.shapes {
                if let egui::Shape::Text(shape) = &shape.shape {
                    found.push(shape.galley.job.text.clone());
                }
            }
            full.textures_delta.clear();
        }

        fn key(&mut self, key: Key) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            self.frame(Vec::new());
        }

        fn write(&mut self, text: &str) {
            for sign in text.chars() {
                self.frame(vec![Event::Text(sign.to_string())]);
                self.frame(Vec::new());
            }
        }

        fn click(&mut self, pos: Pos2, button: egui::PointerButton) {
            self.frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }
    }

    #[test]
    fn typing_makes_headings_lists_and_tasks() {
        let mut page = Page::new("");
        page.write("## Цель");
        page.key(Key::Enter);
        page.write("- раз");
        page.key(Key::Enter);
        page.write("два");
        page.key(Key::Enter);
        page.key(Key::Enter);
        page.write("[ ] дело");
        assert_eq!(page.text, "## Цель\n- раз\n- два\n- [ ] дело");
        page.key(Key::Home);
        page.write("Важное ");
        assert_eq!(page.text, "## Цель\n- раз\n- два\n- [ ] Важное дело");
        page.key(Key::Home);
        page.key(Key::Backspace);
        assert_eq!(page.text, "## Цель\n- раз\n- два\nВажное дело");
    }

    #[test]
    fn hidden_marks_take_no_place_and_heading_is_larger() {
        let page = Page::new("");
        let text = "## Цель\n**важно** и [@Склад](polygram:370)";
        let lines = note_text::parse(text);
        let widths = |active: Option<Range<usize>>| {
            let job = layout(text, &lines, active.as_ref(), 14.0, 900.0, &|_| None);
            let galley = page.ctx.fonts_mut(|fonts| fonts.layout_job(job));
            assert_eq!(galley.job.text, text);
            galley
                .rows
                .iter()
                .map(|row| row.rect().size())
                .collect::<Vec<_>>()
        };
        let (closed, open) = (widths(None), widths(Some(0..2)));
        assert!(
            open[0].x > closed[0].x + 10.0 && open[1].x > closed[1].x + 15.0,
            "{closed:?} {open:?}"
        );
        assert!(closed[1].x < 180.0, "{closed:?}");
        assert!(closed[0].y > closed[1].y);
    }

    #[test]
    fn right_button_opens_the_menu_and_applies_it() {
        let mut page = Page::new("План на год");
        page.click(egui::pos2(20.0, 12.0), egui::PointerButton::Secondary);
        // Первый кадр область меню только измеряет.
        page.frame(Vec::new());
        page.frame(Vec::new());
        for name in ["Форматирование", "Абзац", "Вставка", "Вырезать", "Вставить"]
        {
            assert!(
                page.found.iter().any(|text| text == name),
                "{name}: {:?}",
                page.found
            );
        }
        let height = 12.0 + 10.0;
        page.frame(vec![Event::PointerMoved(egui::pos2(60.0, height + 60.0))]);
        page.frame(Vec::new());
        page.frame(Vec::new());
        assert!(
            page.found.iter().any(|text| text == "Заголовок 2"),
            "{:?}",
            page.found
        );
        assert!(run(
            &page.ctx.clone(),
            Id::new("note"),
            &mut page.text,
            0..0,
            Command::Paragraph(Paragraph::Heading(2))
        ));
        assert_eq!(page.text, "## План на год");
        page.key(Key::Escape);
        page.frame(Vec::new());
        assert!(!page.found.iter().any(|text| text == "Абзац"));
    }

    #[test]
    fn links_checks_and_mentions_react_to_a_click() {
        let mut page = Page::new("[[План]]\n- [ ] дело\n[@Склад](polygram:370)\nконец");
        page.click(egui::pos2(12.0, 11.0), egui::PointerButton::Primary);
        assert_eq!(page.output.link, Some(Link::Note("План".to_owned())));
        page.click(egui::pos2(8.0, 33.0), egui::PointerButton::Primary);
        assert!(page.text.contains("- [x] дело"), "{}", page.text);
        page.click(egui::pos2(20.0, 55.0), egui::PointerButton::Primary);
        assert_eq!(page.output.mention.as_deref(), Some("370"));
    }

    #[test]
    fn a_date_is_typed_after_the_sign_and_changed_in_the_calendar() {
        let mut page = Page::new("Эфир ");
        page.write("@1.1.2027");
        page.key(Key::Enter);
        assert_eq!(
            page.text.trim_end(),
            "Эфир [@1 января 2027](polygram:date/2027-01-01)"
        );
        page.click(egui::pos2(70.0, 11.0), egui::PointerButton::Primary);
        // Первый кадр окна только измеряет его.
        page.frame(Vec::new());
        page.frame(Vec::new());
        assert!(
            page.output.mention.is_none() && page.found.iter().any(|text| text == "Январь 2027"),
            "{:?}",
            page.found
        );
        assert!(page.found.iter().any(|text| text.starts_with("Один день")));
        page.key(Key::Escape);
        page.frame(Vec::new());
        assert!(!page.found.iter().any(|text| text == "Январь 2027"));
    }

    #[test]
    fn typing_auto_closes_brackets_quotes_and_backtick() {
        let mut page = Page::new("");
        page.write("(a)");
        page.write(" ");
        page.write("[b]");
        page.write(" ");
        page.write("{c}");
        page.write(" ");
        page.write("\"d\"");
        page.write(" ");
        page.write("'e'");
        page.write(" ");
        page.write("«f»");
        page.write(" ");
        page.write("`g`");
        assert_eq!(page.text, "(a) [b] {c} \"d\" 'e' «f» `g`");
    }

    #[test]
    fn list_item_is_dragged_with_the_mouse() {
        let ctx = egui::Context::default();
        polygram_canvas::register_inter_fonts(&ctx);
        let mut text = "1. Первый\n2. Второй\n3. Третий".to_owned();
        let mut line_y = |line: usize| 11.0 + line as f32 * 22.0;
        let from = egui::pos2(8.0, line_y(2));
        let to = egui::pos2(8.0, line_y(0) - 4.0);
        for frame in 0..10 {
            let press = |pos, pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let events = match frame {
                2 => vec![Event::PointerMoved(from), press(from, true)],
                3..=7 => vec![Event::PointerMoved(
                    from + (to - from) * ((frame - 2) as f32 / 5.0),
                )],
                8 => vec![press(to, false)],
                _ => Vec::new(),
            };
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
                time: Some(f64::from(frame) * 0.05),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                Frame::new()
                    .inner_margin(egui::Margin {
                        left: 18,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        let _ = show(
                            ui,
                            Id::new("drag_list"),
                            &mut text,
                            14.0,
                            "",
                            &mut |_| None,
                            &Catalog::default(),
                        );
                    });
            });
            output.textures_delta.clear();
        }
        assert_eq!(text, "1. Третий\n2. Первый\n3. Второй");
        let _ = &mut line_y;
    }
}

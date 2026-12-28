//! Экран «Заметки» и быстрая заметка поверх любого окна.

use chrono::{DateTime, Local, NaiveDate, Utc};
use egui::{Align2, Frame, Key, Margin, Modifiers, Rect, RichText, ScrollArea, Ui, Vec2};

use super::{
    meeting::{main_button, plain_button},
    model::{NOTES_ID, USER_ROOT_ID},
    note_orders,
    notes::{Asked, Notes},
    notes_view::{article, import_button, notice, orders_panel, part, row},
    state::SidebarState,
    style,
    today::{day_line, page},
    todo::{search_field, Stage},
};
use crate::app::PolygramApp;

const ROW: f32 = 46.0;
const LIST: f32 = 270.0;
const ORDERS: f32 = 300.0;
const GAP: f32 = 28.0;
/// Длиннее строку трудно читать.
const TEXT: f32 = 760.0;

/// Заметка, которую записывают, не уходя с карты.
#[derive(Default)]
pub struct Quick {
    /// Заметка появляется с первым знаком: пустые не копятся.
    id: Option<String>,
    text: String,
    shown: bool,
}

enum Line {
    Day(NaiveDate),
    Note(String),
}

fn day(time: DateTime<Utc>) -> NaiveDate {
    time.with_timezone(&Local).date_naive()
}

fn count(number: usize, one: &str, few: &str, many: &str) -> String {
    let word = match (number % 10, number % 100) {
        (_, 11..=14) => many,
        (1, _) => one,
        (2..=4, _) => few,
        _ => many,
    };
    format!("{number} {word}")
}

fn below(state: &SidebarState, text: &str) -> String {
    let orders = note_orders::orders(text, &state.catalog);
    if orders.is_empty() {
        return "Без поручений".to_owned();
    }
    let done = orders.iter().filter_map(|order| state.todo(order.todo.as_ref()?)).filter(|(_, item)| state.stage(item) == Stage::Done).count();
    let all = count(orders.len(), "поручение", "поручения", "поручений");
    if done == 0 { all } else { format!("{all}, выполнено {done}") }
}

fn filter(ui: &mut Ui, state: &SidebarState, notes: &mut Notes) {
    let now = notes.filter.as_ref().and_then(|mark| state.catalog.get(mark)).map_or("Все отметки".to_owned(), |target| target.label());
    let mut picked = None;
    ui.menu_button(now, |ui| {
        ui.set_min_width(220.0);
        if ui.selectable_label(notes.filter.is_none(), "Все отметки").clicked() {
            picked = Some(None);
        }
        ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            for mark in notes.marked().keys().filter_map(|mark| state.catalog.get(mark)) {
                if ui.selectable_label(false, mark.label()).clicked() {
                    picked = Some(Some(mark.id.clone()));
                }
            }
        });
    });
    if let Some(mark) = picked {
        notes.filter = mark;
        ui.close();
    }
}

fn list(ui: &mut Ui, state: &SidebarState, notes: &mut Notes) {
    if main_button(ui, "Новая заметка", true) {
        notes.new_note(USER_ROOT_ID, "");
    }
    ui.add_space(4.0);
    search_field(ui, &mut notes.query, "Найти в заметках");
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        filter(ui, state, notes);
        import_button(ui, notes, USER_ROOT_ID);
        if ui.button("Удалённые").on_hover_text("Удалённые заметки можно вернуть").clicked() {
            notes.asked = Some(Asked::History { note: None });
        }
    });
    ui.add_space(8.0);
    let mut ids = notes.list(USER_ROOT_ID, &[]).to_vec();
    if let Some(mark) = notes.filter.clone() {
        let with = notes.marked().get(&mark).cloned().unwrap_or_default();
        ids.retain(|id| with.contains(id));
    }
    if ids.is_empty() {
        let all = notes.query.trim().is_empty() && notes.filter.is_none();
        ui.label(RichText::new(if all { "Заметок пока нет" } else { "Ничего не найдено" }).font(style::regular(12.5)).color(style::TEXT_DIM));
        return;
    }
    let mut lines = Vec::new();
    let mut last = None;
    // Найденное стоит по совпадению, а не по дням.
    let days = notes.query.trim().is_empty();
    for id in ids {
        let date = notes.get(&id).map(|note| day(note.changed));
        if days && date != last {
            lines.extend(date.map(Line::Day));
            last = date;
        }
        lines.push(Line::Note(id));
    }
    let today = Local::now().date_naive();
    let mut opened = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    ScrollArea::vertical().id_salt("notes_screen_list").auto_shrink([false, false]).show_rows(ui, ROW, lines.len(), |ui, range| {
        for line in &lines[range] {
            match line {
                Line::Day(date) => {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), egui::Sense::hover());
                    ui.painter().text(rect.left_bottom() + Vec2::new(8.0, -8.0), Align2::LEFT_BOTTOM, day_line(*date, today), style::medium(12.0), style::TEXT_MUTED);
                }
                Line::Note(id) => {
                    let Some(note) = notes.get(id) else { continue };
                    if row(ui, ROW, &note.name(), &below(state, &note.text), notes.open.as_ref() == Some(id)) {
                        opened = Some(id.clone());
                    }
                }
            }
        }
    });
    if let Some(id) = opened {
        notes.show(&id);
    }
}

/// Рисует экран вместо карты. `false` — открыто что-то другое.
pub fn show(app: &mut PolygramApp, ui: &mut Ui) -> bool {
    if !app.sidebar.shows(NOTES_ID) {
        return false;
    }
    page(app, ui, "Заметки", "Мысли, решения и поручения. Каждая заметка лежит отдельным файлом.", |app, ui| {
        let state = &mut app.sidebar;
        let mut notes = std::mem::take(&mut state.notes);
        if notes.open.as_ref().is_some_and(|id| notes.get(id).is_none()) {
            notes.open = None;
        }
        notice(ui, &mut notes);
        let area = ui.available_rect_before_wrap();
        let columns = match area.width() {
            width if width >= 1000.0 => 3,
            width if width >= 640.0 => 2,
            _ => 1,
        };
        if columns == 1 {
            if notes.open.is_some() {
                article(ui, state, &mut notes, Some("Все заметки"), true);
            } else {
                list(ui, state, &mut notes);
            }
        } else {
            part(ui, area.with_max_x(area.left() + LIST), |ui| list(ui, state, &mut notes));
            let right = if columns == 3 { ORDERS + GAP } else { 0.0 };
            let middle = Rect::from_min_max(egui::pos2(area.left() + LIST + GAP, area.top()), egui::pos2(area.right() - right, area.bottom()));
            let spare = ((middle.width() - TEXT) / 2.0).max(0.0);
            part(ui, middle.shrink2(Vec2::new(spare, 0.0)), |ui| article(ui, state, &mut notes, None, columns == 2));
            if let Some(id) = notes.open.clone().filter(|_| columns == 3) {
                part(ui, area.with_min_x(area.right() - ORDERS), |ui| {
                    ScrollArea::vertical().id_salt("note_orders").auto_shrink([false, false]).show(ui, |ui| orders_panel(ui, state, &mut notes, &id));
                });
            }
        }
        state.notes = notes;
    });
    true
}

/// Открывает быструю заметку клавишами Alt+N.
pub fn quick_key(app: &mut PolygramApp, ctx: &egui::Context) {
    let pressed = ctx.input_mut(|input| {
        let pressed = input.consume_key(Modifiers::ALT, Key::N);
        if pressed {
            // Та же клавиша не печатает букву в открытом поле.
            input.events.retain(|event| !matches!(event, egui::Event::Text(_)));
        }
        pressed
    });
    if pressed && app.sidebar.quick_note.is_none() {
        app.sidebar.quick_note = Some(Quick::default());
    }
}

pub fn render_quick(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(mut quick) = app.sidebar.quick_note.take() else { return };
    let state = &mut app.sidebar;
    let mut notes = std::mem::take(&mut state.notes);
    let screen = ctx.content_rect();
    let size = Vec2::new(560.0_f32.min(screen.width() - 32.0), 320.0_f32.min(screen.height() - 64.0));
    let (mut done, mut open) = (false, false);
    egui::Area::new(egui::Id::new("quick_note")).order(egui::Order::Middle).default_pos(screen.center() - size / 2.0).movable(true).constrain(true).show(ctx, |ui| {
        polygram_canvas::modal::modal_frame().inner_margin(Margin::same(18)).show(ui, |ui| {
            ui.set_width(size.x - 36.0);
            ui.label(RichText::new("Быстрая заметка").font(style::semibold(16.0)).color(style::TEXT));
            ui.add_space(8.0);
            Frame::new().fill(style::INPUT_BG).corner_radius(6.0).inner_margin(Margin::same(12)).show(ui, |ui| {
                ScrollArea::vertical().id_salt("quick_note_text").max_height(size.y - 140.0).min_scrolled_height(size.y - 140.0).auto_shrink([false, false]).show(ui, |ui| {
                    // Поле не меняет имени, когда заметка записывается: курсор остаётся на месте.
                    let focus = !std::mem::replace(&mut quick.shown, true);
                    let hint = "Просто пишите. «@» отмечает отдел, процесс или показатель.";
                    if let Some(text) = super::notes_view::text_field(ui, state, &mut notes, "quick", &quick.text, focus, hint) {
                        quick.text = text;
                        match quick.id.clone().filter(|id| notes.get(id).is_some()) {
                            Some(id) => notes.write(&id, quick.text.clone()),
                            None if !quick.text.trim().is_empty() => quick.id = Some(notes.add(USER_ROOT_ID, "", &quick.text)),
                            None => {}
                        }
                    }
                });
            });
            if notes.writing_now.as_deref() == Some("quick") {
                notes.writing_now.clone_from(&quick.id);
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                done = main_button(ui, "Готово", true);
                open = plain_button(ui, "Открыть заметку");
            });
        });
    });
    // Список «@» забирает первое нажатие Esc себе.
    let escaped = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    let left = notes.asked.is_some();
    if done || open || escaped || left {
        if quick.text.trim().is_empty() {
            if let Some(id) = &quick.id {
                let opened = notes.open.clone();
                notes.delete(id);
                notes.open = opened.filter(|opened| opened != id);
            }
            quick.id = None;
        }
        if open {
            match &quick.id {
                Some(id) => notes.show(id),
                None => notes.new_note(USER_ROOT_ID, ""),
            }
        }
        state.notes = notes;
        if open {
            app.select_node(NOTES_ID);
        }
        app.serve_notes(ctx, USER_ROOT_ID);
        return;
    }
    state.notes = notes;
    state.quick_note = Some(quick);
}

#[cfg(test)]
mod tests {
    use polygram_core::{Command, NodeKind};

    use super::*;
    use crate::app::mcp::commands::execute;
    use crate::app::sidebar::{
        model::{AGENT_ROOT_ID, TASKS_ID},
        note_send::PLAN,
        sessions::SessionStatus,
        state::{ChatWidget, MessageRole},
        tasks_screen, today,
    };
    use crate::app::test_support::{drawn, test_app};

    fn app(name: &str) -> (PolygramApp, std::path::PathBuf) {
        let (mut app, directory) = test_app(name);
        for (id, name, at, kind) in [("370", "Маркетинг", [0, 0], NodeKind::Department), ("504", "Сайт", [40, 0], NodeKind::Process)] {
            app.apply_cmd(Command::AddObject {
                id: Some(id.to_owned()), name: name.to_owned(), kind, author: None, at: Some(at), parent: None, direction: None, icon: None, description: None,
            });
        }
        let published = app.published();
        app.refresh_catalog(&published);
        (app, directory)
    }

    #[test]
    fn note_orders_become_tasks_and_their_steps_are_seen_everywhere() {
        let (mut app, directory) = app("notes_screen");
        let text = "Идея на январь\n[@Маркетинг](polygram:370) сделать баннер\n[@Я](polygram:user-me) выбрать фото";
        let id = app.sidebar.notes.add(USER_ROOT_ID, "", text);
        app.select_node(NOTES_ID);
        app.sidebar.notes.show(&id);
        assert!(app.sidebar.covers_map());
        for width in [1600.0, 800.0, 420.0] {
            let shown = drawn(&mut app, width, |app, ui| assert!(show(app, ui)));
            assert!(shown.contains("Поручения из заметки: 2") && shown.contains("Сделать баннер"), "{width}: {shown}");
        }
        assert!(drawn(&mut app, 1600.0, |app, ui| assert!(show(app, ui))).contains("2 поручения"));

        let work = app.prepare_note_orders(&id, None).unwrap();
        assert!(app.prepare_note_orders(&id, None).is_none(), "переданное не передаётся второй раз");
        let message = app.sidebar.chats[AGENT_ROOT_ID].last().unwrap().clone();
        assert!(message.text.contains("Маркетинг: Сделать баннер"));
        assert!(matches!(&message.widgets[0], ChatWidget::Note { quote: false, title, .. } if title == "Идея на январь"));
        let context = app.note_orders_context(&work.session_id);
        let todo = app.sidebar.todos["370"][0].clone();
        assert!(context.contains(&todo.id) && context.contains(PLAN) && !context.contains("Выбрать фото"), "{context}");
        // Своё дело человек делает сам: оно сразу в его списке.
        assert_eq!(app.sidebar.stage(&app.sidebar.todos[USER_ROOT_ID][0]), Stage::Next);
        assert_eq!(app.sidebar.stage(&todo), Stage::Working);

        app.select_node(TASKS_ID);
        for width in [1600.0, 800.0, 420.0] {
            let shown = drawn(&mut app, width, |app, ui| assert!(tasks_screen::show(app, ui)));
            assert!(shown.contains("В работе: 1") && shown.contains("Дальше: 1") && shown.contains("Из заметки «Идея на январь»"), "{shown}");
        }
        app.sidebar.append_to_session(AGENT_ROOT_ID, &work.session_id, "Готово".to_owned(), "done".to_owned(), Vec::new());
        app.sidebar.finish_session(AGENT_ROOT_ID, &work.session_id, SessionStatus::Done);
        app.settle_todos();
        assert_eq!(app.sidebar.stage(&app.sidebar.todos["370"][0]), Stage::Waiting);
        assert_eq!(today::waiting(&app).len(), 1);
        app.accept_todo(&todo.id);
        assert_eq!(app.sidebar.stage(&app.sidebar.todos["370"][0]), Stage::Done);
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn poly_on_autopilot_closes_the_task_itself() {
        let (mut app, directory) = app("notes_autopilot");
        let id = app.sidebar.notes.add(USER_ROOT_ID, "План", "[@Сайт](polygram:504) обновить цены");
        app.sidebar.node_configs.entry(AGENT_ROOT_ID.to_owned()).or_default().claude.autopilot = true;
        let work = app.prepare_note_orders(&id, None).unwrap();
        assert!(!app.note_orders_context(&work.session_id).contains(PLAN));
        app.settle_todos();
        assert!(!app.sidebar.todos["504"][0].done);
        app.sidebar.finish_session(AGENT_ROOT_ID, &work.session_id, SessionStatus::Done);
        app.settle_todos();
        assert!(app.sidebar.todos["504"][0].done);
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn attached_note_opens_only_for_the_asked_agent() {
        let (mut app, directory) = app("notes_attached");
        let id = app.sidebar.notes.add(USER_ROOT_ID, "Личное", "Текст заметки");
        let read = |app: &mut PolygramApp, session: &str, extra: serde_json::Value| {
            let mut params = serde_json::json!({ "agent_node": "504", "agent_session": session, "note_id": id });
            params.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            execute(app, if extra.get("text").is_some() { "write_note" } else { "read_note" }, params)
        };
        app.sidebar.start_session("504");
        app.sidebar.append_widget_message_once("504", MessageRole::User, "Привет".to_owned(), "one".to_owned(), Vec::new());
        let session = app.sidebar.session_of_event("504", "one").unwrap();
        // Агент не может приписать вложение сам.
        assert!(read(&mut app, &session, serde_json::json!({ "attached_notes": [id] })).is_err());
        let widget = app.note_widget(&id, None).unwrap();
        app.sidebar.append_widget_message_once("504", MessageRole::User, "Прочитай".to_owned(), "two".to_owned(), vec![widget]);
        // Узел ведёт человек, поэтому каждое сообщение начинает свою сессию: заметка видна только в той, куда её приложили.
        assert!(read(&mut app, &session, serde_json::json!({})).is_err());
        let session = app.sidebar.session_of_event("504", "two").unwrap();
        assert_eq!(read(&mut app, &session, serde_json::json!({})).unwrap()["text"], "Текст заметки");
        assert!(read(&mut app, &session, serde_json::json!({ "text": "Чужая правка", "attached_notes": [id] })).is_err());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn mention_button_opens_the_list() {
        let (mut app, directory) = app("notes_mention");
        app.sidebar.notes.open = Some(app.sidebar.notes.add(USER_ROOT_ID, "", "Идея"));
        app.select_node(NOTES_ID);
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut found: Vec<(String, egui::Pos2)> = Vec::new();
        for frame in 0..8 {
            let mut input = crate::app::test_support::viewport_input(false, false, [0.0, 0.0], [1600.0, 900.0]);
            input.time = Some(f64::from(frame) * 0.05);
            if let (3 | 4, Some((_, pos))) = (frame, found.iter().find(|(text, _)| text == "Отметить")) {
                let button = egui::PointerButton::Primary;
                input.events = vec![egui::Event::PointerMoved(*pos), egui::Event::PointerButton { pos: *pos, button, pressed: frame == 3, modifiers: Default::default() }];
            }
            let mut output = context.run_ui(input, |ui| assert!(show(&mut app, ui)));
            output.textures_delta.clear();
            let texts = output.shapes.iter().filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos + text.galley.size() * 0.5)),
                _ => None,
            });
            found = texts.collect();
        }
        assert!(found.iter().any(|(text, _)| text.starts_with("Отделы")), "список не открылся: {found:?}");
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn quick_note_is_kept_only_when_something_is_written() {
        let (mut app, directory) = app("quick_note");
        app.sidebar.quick_note = Some(Quick::default());
        let shown = drawn(&mut app, 420.0, |app, ui| render_quick(app, ui.ctx()));
        assert!(shown.contains("Быстрая заметка") && app.sidebar.quick_note.is_some());
        assert!(app.sidebar.notes.items().is_empty());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

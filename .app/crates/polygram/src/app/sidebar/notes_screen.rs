//! Экран «Заметки»: список в порядке человека или по дням и открытая заметка.

use chrono::{DateTime, Local, NaiveDate, Utc};
use egui::{Align2, Frame, Label, Margin, RichText, ScrollArea, Sense, Ui, Vec2};
use egui_lucide::Lucide;

use super::{
    day::day_line,
    model::{NOTES_ID, USER_ROOT_ID},
    note_dates::{say, Term},
    notes::{Asked, Notes},
    notes_view::{article, notice, own_row, part, place, put_down, row, scroll_near_edge},
    process::{header_button, HEADER},
    state::SidebarState,
    style,
};
use crate::app::{calendar::Span, controls, PolygramApp};

const ROW: f32 = 46.0;
/// Уже этой ширины список и заметка показываются по очереди.
const WIDE: f32 = 640.0;
const LIST: f32 = 270.0;
const GAP: f32 = 28.0;
/// Длиннее строку трудно читать.
const TEXT: f32 = 760.0;

enum Line {
    Day(NaiveDate),
    Note(String),
}

fn day(time: DateTime<Utc>) -> NaiveDate {
    time.with_timezone(&Local).date_naive()
}

fn filter(ui: &mut Ui, state: &SidebarState, notes: &mut Notes) {
    const ALL: &str = "Все отметки";
    let now = notes
        .filter
        .as_ref()
        .and_then(|mark| state.catalog.get(mark))
        .map_or(ALL.to_owned(), |target| {
            target.name.chars().take(14).collect()
        });
    let (current, mut picked) = (notes.filter.clone(), None);
    controls::menu(
        ui,
        Some(Lucide::AtSign),
        RichText::new(now).font(style::medium(14.0)),
        false,
        |ui| {
            ui.set_width(260.0);
            if controls::menu_item(ui, None, ALL, current.is_none()) {
                picked = Some(None);
            }
            ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for mark in notes
                    .marked()
                    .keys()
                    .filter_map(|mark| state.catalog.get(mark))
                {
                    if controls::menu_item(
                        ui,
                        None,
                        &mark.label(),
                        current.as_ref() == Some(&mark.id),
                    ) {
                        picked = Some(Some(mark.id.clone()));
                    }
                }
            });
        },
    );
    if let Some(mark) = picked {
        notes.filter = mark;
    }
}

/// Строки заметок с датами, собранные по дням.
fn dates(ui: &mut Ui, notes: &mut Notes, ids: &[String]) {
    let today = Local::now().date_naive();
    ui.horizontal_wrapped(|ui| {
        for (term, name) in Term::ALL {
            let own = notes
                .own_term
                .filter(|_| term == Term::Own)
                .map(|own| say(own, today));
            if controls::tab(ui, own.as_deref().unwrap_or(name), notes.term == term) {
                notes.picking = (term == Term::Own && notes.picking.is_none()).then(Span::default);
                notes.term = term;
            }
        }
    });
    if let Some(mut span) = notes.picking.take() {
        ui.add_space(8.0);
        let chosen = span.ui(ui, notes.own_term, today);
        let done = chosen.is_some_and(|(_, done)| done);
        notes.own_term = chosen.map(|(own, _)| own).or(notes.own_term);
        notes.picking = (!done).then_some(span);
    }
    ui.add_space(8.0);
    let (term, own) = (notes.term, notes.own_term);
    if term == Term::Own && own.is_none() {
        return;
    }
    let shown: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    let all = notes.dated().filter(|(_, id)| shown.contains(id));
    let found: Vec<_> = term
        .choose(own, today, all)
        .into_iter()
        .map(|(dated, id)| (dated.clone(), id.to_owned()))
        .collect();
    if found.is_empty() {
        let text = "На этот срок дат нет. Дату в заметке ставит знак «@».";
        ui.add(
            Label::new(
                RichText::new(text)
                    .font(style::regular(12.0))
                    .color(style::TEXT_DIM),
            )
            .wrap(),
        );
        return;
    }
    let mut lines = Vec::new();
    let mut last = String::new();
    for (index, (dated, _)) in found.iter().enumerate() {
        let (from, to) = dated.dates;
        let day = match () {
            () if to < today => format!("{}, прошло", day_line(from, today)),
            () if from < today => "Идёт сейчас".to_owned(),
            () => day_line(from, today),
        };
        if day != last {
            lines.push(Err(day.clone()));
            last = day;
        }
        lines.push(Ok(index));
    }
    let mut opened = None;
    ui.spacing_mut().item_spacing.y = 4.0;
    ScrollArea::vertical()
        .id_salt("notes_dates")
        .auto_shrink([false, false])
        .show_rows(ui, ROW, lines.len(), |ui, range| {
            for line in &lines[range] {
                match line {
                    Err(day) => day_title(ui, day),
                    Ok(index) => {
                        let (dated, id) = &found[*index];
                        let Some(note) = notes.get(id) else { continue };
                        let name = note.name();
                        let several =
                            (dated.dates.0 != dated.dates.1).then(|| say(dated.dates, today));
                        let (title, below) = if dated.line.is_empty() || dated.line == name {
                            (name, String::new())
                        } else {
                            (dated.line.clone(), name)
                        };
                        let below = [several, Some(below)]
                            .into_iter()
                            .flatten()
                            .filter(|part| !part.is_empty())
                            .collect::<Vec<_>>()
                            .join(" / ");
                        if row(ui, ROW, &title, &below, notes.open.as_ref() == Some(id)) {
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

fn day_title(ui: &mut Ui, day: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
    ui.painter().text(
        rect.left_bottom() + Vec2::new(8.0, -8.0),
        Align2::LEFT_BOTTOM,
        day,
        style::medium(12.0),
        style::TEXT_MUTED,
    );
}

fn list(ui: &mut Ui, state: &SidebarState, notes: &mut Notes) {
    super::notes_view::search_and_new(ui, notes, USER_ROOT_ID);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        filter(ui, state, notes);
        if controls::toggle(ui, Lucide::CalendarDays, "Заметки по датам", notes.by_dates).clicked()
        {
            notes.by_dates ^= true;
        }
        const OWN: &str = "Мой порядок";
        const DAYS: &str = "По дням";
        controls::menu(
            ui,
            Some(Lucide::ArrowUpDown),
            RichText::new(if notes.by_day { DAYS } else { OWN }).font(style::medium(14.0)),
            false,
            |ui| {
                ui.set_width(220.0);
                for (name, by_day) in [(OWN, false), (DAYS, true)] {
                    if controls::menu_item(ui, None, name, notes.by_day == by_day) {
                        notes.by_day = by_day;
                    }
                }
                ui.separator();
                if controls::menu_item(ui, Some(Lucide::Trash), "Удалённые заметки", false)
                {
                    notes.asked = Some(Asked::History { note: None });
                }
            },
        );
    });
    ui.add_space(8.0);
    let mut ids = notes.list(USER_ROOT_ID, &[]).to_vec();
    if let Some(mark) = notes.filter.clone() {
        let with = notes.marked().get(&mark).cloned().unwrap_or_default();
        ids.retain(|id| with.contains(id));
    }
    if notes.by_dates {
        dates(ui, notes, &ids);
        return;
    }
    if ids.is_empty() {
        let all = notes.query.trim().is_empty() && notes.filter.is_none();
        ui.label(
            RichText::new(if all {
                "Заметок пока нет"
            } else {
                "Ничего не найдено"
            })
            .font(style::regular(12.0))
            .color(style::TEXT_DIM),
        );
        return;
    }
    let mut lines = Vec::new();
    let mut last = None;
    // Найденное стоит по совпадению, а не по дням.
    let days = notes.by_day && notes.query.trim().is_empty();
    for id in &ids {
        let date = notes.get(id).map(|note| day(note.changed));
        if days && date != last {
            lines.extend(date.map(Line::Day));
            last = date;
        }
        lines.push(Line::Note(id.clone()));
    }
    let today = Local::now().date_naive();
    let (mut opened, mut moved) = (None, None);
    ui.spacing_mut().item_spacing.y = 4.0;
    ScrollArea::vertical()
        .id_salt("notes_screen_list")
        .auto_shrink([false, false])
        .show_rows(ui, ROW, lines.len(), |ui, range| {
            for line in &lines[range] {
                match line {
                    Line::Day(date) => {
                        day_title(ui, &day_line(*date, today));
                    }
                    Line::Note(id) => {
                        let Some(note) = notes.get(id) else { continue };
                        let picked = notes.open.as_ref() == Some(id);
                        if own_row(
                            ui,
                            ROW,
                            id,
                            &note.name(),
                            &place(state, note, USER_ROOT_ID),
                            picked,
                            notes.movable(),
                            &mut moved,
                        ) {
                            opened = Some(id.clone());
                        }
                    }
                }
            }
            scroll_near_edge(ui);
        });
    put_down(notes, &ids, moved);
    if let Some(id) = opened {
        notes.show(&id);
    }
}

/// Общий вид экрана над картой: кнопки, название, подпись и содержимое.
fn page(
    app: &mut PolygramApp,
    ui: &mut Ui,
    title: &str,
    below: &str,
    contents: impl FnOnce(&mut PolygramApp, &mut Ui),
) {
    let (mut tree, mut map) = (false, false);
    egui::CentralPanel::default()
        .frame(Frame::new().fill(style::BG))
        .show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin {
                    left: 24,
                    top: 16,
                    right: 24,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), HEADER),
                        Sense::hover(),
                    );
                    let hint = if app.sidebar.tree_hidden {
                        ("panel-left-open", "Показать боковую панель")
                    } else {
                        ("panel-left-close", "Скрыть")
                    };
                    tree = header_button(ui, rect.left_top(), hint.0, hint.1, false).1;
                    map = header_button(
                        ui,
                        egui::pos2(rect.right() - HEADER, rect.top()),
                        "minimize-2",
                        "Вернуть карту",
                        false,
                    )
                    .1;
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(title)
                            .font(style::semibold(26.0))
                            .color(style::TEXT),
                    );
                    ui.add(
                        Label::new(
                            RichText::new(below)
                                .font(style::regular(12.0))
                                .color(style::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_space(16.0);
                    contents(app, ui);
                });
        });
    app.sidebar.tree_hidden ^= tree;
    if map {
        app.sidebar.full = false;
        app.sidebar.pinned = true;
        app.sidebar.select_poly();
    }
}

/// Рисует экран вместо карты. `false` — открыто что-то другое.
pub fn show(app: &mut PolygramApp, ui: &mut Ui) -> bool {
    if !app.sidebar.shows(NOTES_ID) {
        return false;
    }
    page(
        app,
        ui,
        "Заметки",
        "Мысли и решения. Каждая заметка лежит отдельным файлом.",
        |app, ui| {
            let state = &mut app.sidebar;
            let mut notes = std::mem::take(&mut state.notes);
            if notes
                .open
                .as_ref()
                .is_some_and(|id| notes.get(id).is_none())
            {
                notes.open = None;
            }
            notice(ui, &mut notes);
            let area = ui.available_rect_before_wrap();
            if area.width() < WIDE {
                if notes.open.is_some() {
                    article(ui, state, &mut notes, Some("Все заметки"));
                } else {
                    list(ui, state, &mut notes);
                }
            } else {
                part(ui, area.with_max_x(area.left() + LIST), |ui| {
                    list(ui, state, &mut notes)
                });
                let text = area.with_min_x(area.left() + LIST + GAP);
                let spare = ((text.width() - TEXT) / 2.0).max(0.0);
                part(ui, text.shrink2(Vec2::new(spare, 0.0)), |ui| {
                    article(ui, state, &mut notes, None)
                });
            }
            state.notes = notes;
        },
    );
    true
}

#[cfg(test)]
mod tests {
    use polygram_core::{Command, NodeKind};

    use super::*;
    use crate::app::mcp::commands::execute;
    use crate::app::sidebar::state::MessageRole;
    use crate::app::test_support::{drawn, labelled, test_app};

    fn app(name: &str) -> (PolygramApp, std::path::PathBuf) {
        let (mut app, directory) = test_app(name);
        for (id, name, at, kind) in [
            ("370", "Маркетинг", [0, 0], NodeKind::Department),
            ("504", "Сайт", [40, 0], NodeKind::Process),
        ] {
            app.apply_cmd(Command::AddObject {
                id: Some(id.to_owned()),
                name: name.to_owned(),
                kind,
                author: None,
                at: Some(at),
                parent: None,
                direction: None,
                icon: None,
                description: None,
            });
        }
        let published = app.published();
        app.refresh_catalog(&published);
        (app, directory)
    }

    #[test]
    fn a_marked_line_stays_a_thought() {
        let (mut app, directory) = app("notes_screen");
        let text =
            "Идея на январь\n[@Маркетинг](polygram:370/todo_7) сделать баннер\n- [ ] выбрать фото";
        let id = app.sidebar.notes.add(USER_ROOT_ID, "", text);
        app.select_node(NOTES_ID);
        app.sidebar.notes.show(&id);
        assert!(app.sidebar.covers_map());
        for width in [1600.0, 800.0, 420.0] {
            let shown = drawn(&mut app, width, |app, ui| assert!(show(app, ui)));
            assert!(
                shown.contains("Маркетинг") && shown.contains("сделать баннер"),
                "{width}: {shown}"
            );
            assert!(
                !shown.to_lowercase().contains("поручени") && !shown.contains("Передать Поли"),
                "{width}: {shown}"
            );
        }
        assert_eq!(
            app.sidebar.notes.get(&id).unwrap().text,
            text,
            "просмотр заметку не меняет"
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn attached_note_opens_only_for_the_asked_agent() {
        let (mut app, directory) = app("notes_attached");
        let id = app
            .sidebar
            .notes
            .add(USER_ROOT_ID, "Личное", "Текст заметки");
        let read = |app: &mut PolygramApp, session: &str, extra: serde_json::Value| {
            let mut params =
                serde_json::json!({ "agent_node": "504", "agent_session": session, "note_id": id });
            params
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            execute(
                app,
                if extra.get("text").is_some() {
                    "write_note"
                } else {
                    "read_note"
                },
                params,
            )
        };
        app.sidebar.start_session("504");
        app.sidebar.append_widget_message_once(
            "504",
            MessageRole::User,
            "Привет".to_owned(),
            "one".to_owned(),
            Vec::new(),
        );
        let session = app.sidebar.session_of_event("504", "one").unwrap();
        // Агент не может приписать вложение сам.
        assert!(read(
            &mut app,
            &session,
            serde_json::json!({ "attached_notes": [id] })
        )
        .is_err());
        let widget = app.note_widget(&id, None).unwrap();
        app.sidebar.append_widget_message_once(
            "504",
            MessageRole::User,
            "Прочитай".to_owned(),
            "two".to_owned(),
            vec![widget],
        );
        // Узел ведёт человек, поэтому каждое сообщение начинает свою сессию: заметка видна только в той, куда её приложили.
        assert!(read(&mut app, &session, serde_json::json!({})).is_err());
        let session = app.sidebar.session_of_event("504", "two").unwrap();
        assert_eq!(
            read(&mut app, &session, serde_json::json!({})).unwrap()["text"],
            "Текст заметки"
        );
        assert!(read(
            &mut app,
            &session,
            serde_json::json!({ "text": "Чужая правка", "attached_notes": [id] })
        )
        .is_err());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_note_is_dragged_with_the_mouse() {
        let (mut app, directory) = app("notes_drag");
        let [low, _, top] = ["Нижняя", "Средняя", "Верхняя"]
            .map(|title| app.sidebar.notes.add(USER_ROOT_ID, title, ""));
        app.select_node(NOTES_ID);
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut seen: Vec<(String, egui::Pos2)> = Vec::new();
        let mut from = egui::Pos2::ZERO;
        let mut to = egui::Pos2::ZERO;
        for frame in 0..12 {
            let mut input =
                crate::app::test_support::viewport_input(false, false, [0.0, 0.0], [1600.0, 900.0]);
            input.time = Some(f64::from(frame) * 0.05);
            let at = |name: &str| {
                seen.iter()
                    .find(|(text, _)| text == name)
                    .map(|(_, at)| *at)
                    .unwrap()
            };
            let press = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            if frame == 3 {
                (from, to) = (at("Нижняя"), at("Верхняя") - Vec2::new(0.0, 6.0));
            }
            input.events = match frame {
                3 => vec![egui::Event::PointerMoved(from), press(from, true)],
                4..=8 => vec![egui::Event::PointerMoved(
                    from + (to - from) * ((frame - 3) as f32 / 5.0),
                )],
                9 => vec![press(to, false)],
                _ => Vec::new(),
            };
            let mut output = context.run_ui(input, |ui| assert!(show(&mut app, ui)));
            output.textures_delta.clear();
            let texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        text.pos + text.galley.size() * 0.5,
                    )),
                    _ => None,
                });
            seen = texts.collect();
        }
        assert_eq!(app.sidebar.notes.list(USER_ROOT_ID, &[])[..2], [low, top]);
        assert!(
            app.sidebar.notes.open.is_none(),
            "перенос заметку не открывает"
        );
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
        context.enable_accesskit();
        let mut mark = None;
        let mut found: Vec<(String, egui::Pos2)> = Vec::new();
        for frame in 0..8 {
            let mut input =
                crate::app::test_support::viewport_input(false, false, [0.0, 0.0], [1600.0, 900.0]);
            input.time = Some(f64::from(frame) * 0.05);
            if let (3 | 4, Some(pos)) = (frame, mark) {
                let button = egui::PointerButton::Primary;
                input.events = vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button,
                        pressed: frame == 3,
                        modifiers: Default::default(),
                    },
                ];
            }
            let mut output = context.run_ui(input, |ui| assert!(show(&mut app, ui)));
            output.textures_delta.clear();
            if let Some(pos) = labelled(&output, "Поставить дату или") {
                mark = Some(pos);
            }
            let texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        text.pos + text.galley.size() * 0.5,
                    )),
                    _ => None,
                });
            found = texts.collect();
        }
        assert!(
            found.iter().any(|(text, _)| text.starts_with("Отделы")),
            "список не открылся: {found:?}"
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn open_note_shows_owner_and_all_entities_have_chat_notes_and_mentions_tabs() {
        let (mut app, directory) = app("notes_owner_tabs");
        let dept_note = app.sidebar.notes.add(
            "370",
            "План",
            "Задача для [@Сайт](polygram:504) и [@Поли](polygram:agent-poly)",
        );
        app.sidebar.notes.show(&dept_note);
        app.select_node(NOTES_ID);
        let shown = drawn(&mut app, 1200.0, |app, ui| assert!(show(app, ui)));
        assert!(
            shown.contains("Отдел «Маркетинг» (#370)"),
            "нет владельца: {shown}"
        );

        let user = crate::app::sidebar::model::SidebarTarget::user("Андрей");
        let poly = crate::app::sidebar::model::SidebarTarget::poly();
        let dept = crate::app::sidebar::model::SidebarTarget::resolve(
            &app.canvas.objects,
            Some("370"),
        );
        let proc_target = crate::app::sidebar::model::SidebarTarget::resolve(
            &app.canvas.objects,
            Some("504"),
        );
        for target in [user, poly, dept, proc_target] {
            assert_eq!(
                crate::app::sidebar::process::tabs_for_test(&target),
                &[
                    crate::app::sidebar::state::Tab::Chat,
                    crate::app::sidebar::state::Tab::Notes,
                ]
            );
        }

        let mut state = std::mem::take(&mut app.sidebar);
        state.notes.section = super::super::notes::NotesSection::Mentions;
        let ctx = egui::Context::default();
        polygram_canvas::register_inter_fonts(&ctx);
        let mut output = ctx.run_ui(
            crate::app::test_support::viewport_input(false, false, [0.0, 0.0], [900.0, 700.0]),
            |ui| super::super::notes_view::render_tab(ui, &mut state, "504"),
        );
        output.textures_delta.clear();
        let text: String = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("Заметки") && text.contains("Упоминания") && text.contains("План"),
            "вкладка Упоминания: {text}"
        );
        app.sidebar = state;
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

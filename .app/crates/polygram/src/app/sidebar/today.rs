//! «Сегодня»: что ждёт человека, что сейчас делается, что принято и сколько потрачено.

use chrono::{Datelike, Local, NaiveDateTime};
use egui::{Align, CornerRadius, CursorIcon, Frame, Label, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};

use super::{
    chat::short_time,
    meeting::{main_button, plain_button},
    process::header_button,
    result_card::CardState,

    sessions::{SessionLink, SessionStatus},
    state::{ChatAction, ChatActionKind, Grant, MessageRole, Tab},
    style,
    todo::TodoState,
};
use crate::app::{claude::ASKED, meetings::LineKind, settings_window::Section, spending::dollars, PolygramApp};

const TIME: &str = "%d.%m.%Y %H:%M";
/// Старые неутверждённые итоги остаются в своих Совещаниях и сюда не попадают.
const MEETING_DAYS: i64 = 7;
/// Сколько знаков важного шага видно до «Разрешить».
const STEP_SHOWN: usize = 400;

#[derive(Clone, Debug)]
enum Press {
    Do(ChatActionKind),
    Session(SessionLink),
    Node(String),
    Stop(SessionLink),
}

pub(super) struct Item {
    title: String,
    note: String,
    /// Точное содержание шага, который просят разрешить.
    details: String,
    open: Press,
    buttons: Vec<(&'static str, Press)>,
}

fn moment(label: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(label, TIME).ok()
}

fn date_line(now: NaiveDateTime) -> String {
    const MONTHS: [&str; 12] =
        ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
    const DAYS: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
    format!("{} {}, {}", now.day(), MONTHS[now.month0() as usize], DAYS[now.weekday().num_days_from_monday() as usize])
}

fn duration(from: NaiveDateTime, now: NaiveDateTime) -> String {
    let minutes = (now - from).num_minutes().max(0);
    match minutes {
        0 => "меньше минуты".to_owned(),
        1..=59 => format!("{minutes} мин"),
        _ => format!("{} ч {} мин", minutes / 60, minutes % 60),
    }
}

fn name(app: &PolygramApp, id: &str) -> String {
    app.person_name(id).unwrap_or_else(|| "Удалённый узел".to_owned())
}

/// Всё, что без человека дальше не пойдёт.
pub(super) fn waiting(app: &PolygramApp) -> Vec<Item> {
    let state = &app.sidebar;
    let mut items = Vec::new();
    for id in state.chats.keys() {
        for (index, message, card) in state.open_cards(id) {
            let link = SessionLink { target_id: id.clone(), session_id: message.session_id.clone().unwrap_or_default() };
            let open = Press::Session(link);
            let place = || (id.clone(), index);
            if card.state() == CardState::NoProof {
                let note = format!("{} · нет доказательства, результат не засчитан", card.summary());
                items.push(Item { title: name(app, id), note, details: String::new(), buttons: vec![("Приложить", open.clone())], open });
                continue;
            }
            let (process_id, message_index) = place();
            let accept = Press::Do(ChatActionKind::AcceptResult { process_id, message_index });
            let note = format!("Сдал работу · {} · {}", card.summary(), card.basis_name());
            items.push(Item { title: name(app, id), note, details: String::new(), buttons: vec![("Принять", accept), ("Открыть", open.clone())], open });
        }
    }
    for (id, sessions) in state.sessions.iter().filter(|(id, _)| state.asks_me(id)) {
        for session in sessions.iter().filter(|session| session.status == SessionStatus::AwaitingHuman) {
            let link = SessionLink { target_id: id.clone(), session_id: session.id.clone() };
            let open = Press::Session(link);
            let Some(asked) = session.approval.as_deref() else {
                let note = format!("{} · ждёт Вашего ответа", name(app, id));
                items.push(Item { title: session.title.clone(), note, details: String::new(), buttons: vec![("Ответить", open.clone())], open });
                continue;
            };
            let event = format!("{ASKED}{}", asked.step());
            let question = state.chats.get(id).into_iter().flatten().rfind(|message| message.event_id.as_deref() == Some(&event));
            let full = question.and_then(|message| message.text.split("```").nth(1)).unwrap_or_default().trim();
            let mut details: String = full.chars().take(STEP_SHOWN).collect();
            let whole = details.len() == full.len() && !full.is_empty();
            if !whole {
                details.push('…');
            }
            let answer = |allow| {
                Press::Do(ChatActionKind::AnswerStep {
                    target_id: id.clone(), session_id: session.id.clone(), step: asked.step().to_owned(), allow, grant: Grant::Once,
                })
            };
            // Длинный шаг разрешают в чате, где он виден целиком.
            let buttons = if whole {
                vec![("Разрешить", answer(true)), ("Отклонить", answer(false))]
            } else {
                vec![("Открыть", open.clone()), ("Отклонить", answer(false))]
            };
            items.push(Item { title: asked.what().to_owned(), note: format!("{} ждёт разрешения", name(app, id)), details, open, buttons });
        }
    }
    let oldest = Local::now().naive_local() - chrono::Duration::days(MEETING_DAYS);
    for meeting in state.meetings.values().rev() {
        let Some(last) = meeting.messages.last().filter(|line| moment(&line.time).is_some_and(|time| time >= oldest)) else { continue };
        let note = match last.kind {
            LineKind::Summary if meeting.proposal().is_some() => "Итог совещания ждёт утверждения".to_owned(),
            LineKind::Waiting => format!("Совещание ждёт ответа: {}", last.name),
            _ => continue,
        };
        let open = Press::Node(meeting.id.clone());
        items.push(Item { title: meeting.topic.clone(), note, details: String::new(), buttons: vec![("Открыть", open.clone())], open });
    }
    for (owner, todos) in &state.todos {
        for todo in todos.iter().filter(|todo| !todo.done && todo.state == TodoState::Waiting) {
            let open = Press::Do(ChatActionKind::OpenTodo { target_id: owner.clone() });
            let note = format!("Задача · {}", name(app, owner));
            items.push(Item { title: todo.title.clone(), note, details: String::new(), buttons: vec![("Открыть", open.clone())], open });
        }
    }
    items
}

fn working(app: &PolygramApp, now: NaiveDateTime) -> Vec<Item> {
    let state = &app.sidebar;
    let mut items = Vec::new();
    for (id, sessions) in &state.sessions {
        for session in sessions.iter().filter(|session| session.status == SessionStatus::Running) {
            // Продолженная сессия могла начаться давно: время считается от последнего поручения.
            let messages = state.chats.get(id).into_iter().flatten();
            let asked = messages.filter(|message| message.session_id.as_deref() == Some(&session.id)).rfind(|message| message.role == MessageRole::User);
            let from = asked.and_then(|message| moment(&message.time)).or_else(|| moment(&session.started));
            let mut parts: Vec<String> = from.map(|from| duration(from, now)).into_iter().collect();
            let activity = app.claude.activity(id, &session.id);
            let link = SessionLink { target_id: id.clone(), session_id: session.id.clone() };
            // Остановить отсюда можно только работу Claude Code, которую ведёт этот компьютер.
            let buttons = if activity.is_some() { vec![("Остановить", Press::Stop(link.clone()))] } else { Vec::new() };
            parts.extend(activity);
            if !session.device.is_empty() {
                parts.push(format!("на компьютере {}", session.device));
            }
            items.push(Item { title: name(app, id), note: parts.join(" · "), details: String::new(), open: Press::Session(link), buttons });
        }
    }
    items
}

fn accepted(app: &PolygramApp, now: NaiveDateTime) -> Vec<Item> {
    let today = now.format("%d.%m.%Y ").to_string();
    let user = app.user_shown();
    let mut items = Vec::new();
    for (id, messages) in &app.sidebar.chats {
        for message in messages {
            let Some(card) = message.result.as_deref().filter(|card| card.state() == CardState::Accepted && card.accepted_at.starts_with(&today)) else {
                continue;
            };
            let who = if card.accepted_by == user { "приняли Вы".to_owned() } else { format!("принял {}", card.accepted_by) };
            let note = format!("{} · {} · {who} · {}", card.summary(), card.basis_name(), short_time(&card.accepted_at));
            let open = Press::Session(SessionLink { target_id: id.clone(), session_id: message.session_id.clone().unwrap_or_default() });
            items.push((card.accepted_at.clone(), Item { title: name(app, id), note, details: String::new(), open, buttons: Vec::new() }));
        }
    }
    items.sort_by(|one, other| other.0.cmp(&one.0));
    items.into_iter().map(|(_, item)| item).collect()
}

fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.add(Label::new(RichText::new(text).font(style::regular(12.5)).color(style::TEXT_MUTED)).wrap());
}

fn section(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui)) {
    Frame::new().fill(style::INPUT_BG).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(Label::new(RichText::new(title).font(style::semibold(15.0)).color(style::TEXT)).wrap());
            ui.add_space(6.0);
            contents(ui);
        });
    });
    ui.add_space(14.0);
}

fn render_items(ui: &mut Ui, items: Vec<Item>, empty: &str, pressed: &mut Option<Press>) {
    if items.is_empty() {
        small(ui, empty);
    }
    for (index, item) in items.into_iter().enumerate() {
        ui.push_id(index, |ui| {
            if index > 0 {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 13.0), Sense::hover());
                ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, style::CHIP_BORDER));
            }
            let title = Label::new(RichText::new(&item.title).font(style::medium(14.0)).color(style::TEXT)).wrap().selectable(false).sense(Sense::click());
            if ui.add(title).on_hover_text("Открыть чат").on_hover_cursor(CursorIcon::PointingHand).clicked() {
                *pressed = Some(item.open);
            }
            small(ui, item.note);
            if !item.details.is_empty() {
                Frame::new().fill(style::PROOF_BG).corner_radius(CornerRadius::same(4)).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.add(Label::new(RichText::new(&item.details).font(style::mono(11.0)).color(style::TEXT_SECONDARY)).wrap());
                });
            }
            if !item.buttons.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, press) in item.buttons {
                        let main = matches!(label, "Принять" | "Разрешить");
                        if if main { main_button(ui, label, true) } else { plain_button(ui, label) } {
                            *pressed = Some(press);
                        }
                    }
                });
            }
        });
    }
}

fn render_spending(ui: &mut Ui, app: &PolygramApp) -> bool {
    let (nodes, limit) = app.spent_today();
    let total: u64 = nodes.iter().map(|(_, amount)| amount).sum();
    ui.label(RichText::new(dollars(total)).font(style::semibold(28.0)).color(style::TEXT));
    if let Some(limit) = limit {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
        ui.painter().rect_filled(rect, 4.0, style::BORDER);
        let part = if limit == 0 { 1.0 } else { (total as f64 / limit as f64).min(1.0) as f32 };
        ui.painter().rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width() * part, 8.0)), 4.0, style::TEXT);
        small(ui, format!("из {} на день", dollars(limit)));
    } else {
        small(ui, "Предел на день не задан");
    }
    ui.add_space(6.0);
    for (id, amount) in nodes {
        small(ui, format!("{}: {}", name(app, &id), dollars(amount)));
    }
    ui.add_space(6.0);
    plain_button(ui, if limit.is_some() { "Изменить предел" } else { "Задать предел" })
}

/// Рисует экран вместо карты. `false` — открыто что-то другое.
pub fn show(app: &mut PolygramApp, ui: &mut Ui) -> bool {
    if !app.sidebar.shows_today() {
        return false;
    }
    let now = Local::now().naive_local();
    let mut pressed = None;
    let (mut limit, mut tree, mut map) = (false, false, false);
    egui::CentralPanel::default().frame(Frame::new().fill(style::BG)).show(ui, |ui| {
        Frame::new().inner_margin(Margin { left: 24, top: 16, right: 24, bottom: 0 }).show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
            let hint = if app.sidebar.tree_hidden { ("panel-left-open", "Показать боковую панель") } else { ("panel-left-close", "Скрыть") };
            tree = header_button(ui, rect.left_top(), hint.0, hint.1, false).1;
            map = header_button(ui, egui::pos2(rect.right() - 26.0, rect.top()), "minimize-2", "Вернуть карту", false).1;
            ui.add_space(10.0);
            ui.label(RichText::new("Сегодня").font(style::semibold(26.0)).color(style::TEXT));
            small(ui, date_line(now));
            ui.add_space(16.0);
            ScrollArea::vertical().id_salt("today_scroll").auto_shrink([false, false]).show(ui, |ui| {
                let columns = match ui.available_width() {
                    width if width >= 1100.0 => 4,
                    width if width >= 640.0 => 2,
                    _ => 1,
                };
                let (waits, works, done) = (waiting(app), working(app, now), accepted(app, now));
                let titles = [format!("Ждут Вас: {}", waits.len()), format!("Работают: {}", works.len()), format!("Принято: {}", done.len())];
                let mut lists = [Some((waits, "Всё разобрано.")), Some((works, "Сейчас никто не работает.")), Some((done, "Сегодня ещё ничего не принято."))];
                ui.columns(columns, |columns| {
                    let count = columns.len();
                    for index in 0..4 {
                        let ui = &mut columns[index % count];
                        ui.push_id(index, |ui| match lists.get_mut(index).and_then(Option::take) {
                            Some((items, empty)) => section(ui, &titles[index], |ui| render_items(ui, items, empty, &mut pressed)),
                            None => section(ui, "Потрачено сегодня", |ui| limit = render_spending(ui, app)),
                        });
                    }
                });
            });
        });
    });
    // Минуты работы и расходы меняются сами.
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    app.sidebar.tree_hidden ^= tree;
    if map {
        app.sidebar.full = false;
        app.sidebar.pinned = true;
        app.sidebar.select_poly();
    }
    if limit {
        app.open_settings(Section::Agents);
    }
    match pressed {
        Some(Press::Do(kind)) => app.execute_chat_action(ChatAction { id: "today".to_owned(), label: String::new(), kind }),
        Some(Press::Session(link)) => {
            app.open_session(&link);
            app.sidebar.pinned = true;
        }
        Some(Press::Node(id)) => {
            app.select_node(&id);
            app.sidebar.tab = Tab::Chat;
            app.sidebar.pinned = true;
        }
        Some(Press::Stop(link)) => app.stop_claude_session(&link.target_id, &link.session_id),
        None => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sidebar::model::TODAY_ID;
    use crate::app::sidebar::result_report::{tests::app_with_consumer, Outcome, ResultReport};
    use crate::app::conversation::Marker;
    use crate::app::test_support::viewport_input;

    fn screen(app: &mut PolygramApp, width: f32) -> String {
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut shown = String::new();
        for _ in 0..3 {
            let mut input = viewport_input(false, false, [0.0, 0.0], [width, 900.0]);
            input.screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 900.0)));
            let mut output = context.run_ui(input, |ui| assert!(show(app, ui)));
            output.textures_delta.clear();
            shown.clear();
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape {
                    let right = text.pos.x + text.galley.rect.right();
                    assert!(right <= width + 1.0, "{} вышел за край окна {width}", text.galley.text());
                    shown += &format!("{}\n", text.galley.text());
                }
            }
        }
        shown
    }

    #[test]
    fn waiting_result_moves_to_accepted() {
        let (mut app, directory) = app_with_consumer("today");
        app.select_node(TODAY_ID);
        assert!(app.sidebar.shows_today() && app.sidebar.covers_map());
        assert!(screen(&mut app, 1600.0).contains("Всё разобрано."));

        app.sidebar.chats.get_mut("205").unwrap()[0].text += ": https://polygram.id/leads";
        let report = ResultReport {
            process_id: "205".to_owned(), message_index: 0, values: [("лиды".to_owned(), "+2".to_owned())].into(), error: None,
        };
        assert_eq!(app.apply_result_report(&report, Some("«Процесс 205»"), Marker::Worker), Ok(Outcome::Waiting));
        for width in [1600.0, 800.0, 420.0] {
            let shown = screen(&mut app, width);
            assert!(shown.contains("Ждут Вас: 1") && shown.contains("Принять"), "{shown}");
        }
        let item = waiting(&app).remove(0);
        let Press::Do(kind) = item.buttons[0].1.clone() else { panic!("{:?}", item.buttons) };
        app.execute_chat_action(ChatAction { id: "today".to_owned(), label: String::new(), kind });
        assert!(waiting(&app).is_empty());
        let shown = screen(&mut app, 1600.0);
        assert!(shown.contains("Принято: 1") && shown.contains("приняли Вы"), "{shown}");

        // Экран не узел: сверка с картой его не сбрасывает.
        app.sidebar.selected_tree = Some(TODAY_ID.to_owned());
        assert!(app.sidebar.shows_today());
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove today directory");
    }
}

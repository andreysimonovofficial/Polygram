//! Экран Совещания: состав, переписка участников и общий звонок.

use egui::{
    Align, Button, Color32, ComboBox, CornerRadius, Frame, Key, Label, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui, Vec2,
};

use egui_lucide::Lucide;

use super::{
    chat, composer, markdown,
    model::{SidebarTarget, AGENT_ROOT_ID, USER_ROOT_ID},
    process::{column, header_button, panel, COLUMN},
    state::{ChatAction, ChatWidget, Dragged, SidebarState},
    style, text,
};
use crate::app::{
    meetings::{Draft, Line, LineKind, Meeting, Part},
    voice::VoicePanelData,
    PolygramApp,
};

/// Ниже этой ширины кнопки шапки переходят на свою строку.
const WIDE: f32 = 560.0;
const DARK: Color32 = Color32::from_rgb(0x1E, 0x1E, 0x1E);
const DARK_MUTED: Color32 = Color32::from_rgb(0x52, 0x52, 0x5B);

struct Person {
    id: String,
    name: String,
    agent: bool,
    voice: &'static str,
}

/// Всё, что экран показывает кроме самой переписки.
struct View {
    meeting: Meeting,
    people: Vec<Person>,
    /// Агенты, к которым можно обратиться через «@».
    agents: Vec<SidebarTarget>,
    activity: Option<String>,
    partial: Option<String>,
    question: Option<(String, String, Vec<ChatWidget>)>,
    call: Option<CallView>,
    call_error: Option<String>,
    voice: VoicePanelData,
}

struct CallView {
    speaker: Option<String>,
    text: String,
    level: f32,
    muted: bool,
    hearing: bool,
    ready: bool,
}

#[derive(Default)]
struct Pressed {
    members: bool,
    ring: bool,
    stop: bool,
    send: bool,
    dictate: bool,
    mute: bool,
    hang_up: bool,
    close_notice: bool,
    close_error: bool,
    widgets: Vec<ChatAction>,
    chair: Option<String>,
    /// Узел из древа, который надо добавить в состав.
    invite: Option<String>,
    link: Option<(markdown::Link, String)>,
    /// Итог, который человек утверждает.
    approve: Option<String>,
}

impl View {
    fn name(&self, id: &str) -> &str {
        self.people.iter().find(|person| person.id == id).map_or("", |person| &person.name)
    }

    /// Чьи слова сейчас звучат или готовятся.
    fn speaker(&self) -> Option<&str> {
        let turn = self.meeting.round.as_ref().and_then(|round| round.turn.as_ref()).map(|turn| turn.node.as_str());
        match &self.call {
            Some(call) => call.speaker.as_deref(),
            None => turn,
        }
    }

    fn next(&self) -> Option<&str> {
        let next = self.meeting.round.as_ref()?.next(&self.meeting.chair)?;
        (!self.name(next).is_empty()).then_some(next)
    }

    fn state_line(&self) -> Option<String> {
        if !self.meeting.device.is_empty() {
            return Some(format!("Обсуждение идёт на компьютере {}", self.meeting.device));
        }
        let round = self.meeting.round.as_ref()?;
        let Some(turn) = &round.turn else { return Some("Обсуждение начинается…".to_owned()) };
        let name = self.name(&turn.node);
        if self.question.is_some() {
            return Some(format!("{name} ждёт Вашего разрешения"));
        }
        let waits = self.activity.as_deref().filter(|activity| activity.contains("ждёт"));
        if let Some(waits) = waits {
            return Some(format!("{name}: {}", waits.trim_start_matches("Агент ")));
        }
        Some(match turn.part {
            Part::Sum => format!("{name} подводит итог"),
            Part::Lead => format!("{name} решает, кому дать слово"),
            Part::Speak => match self.next() {
                Some(next) => format!("Говорит {name}, дальше {}", self.name(next)),
                None => format!("Говорит {name}"),
            },
        })
    }

    /// Кто ответит на это сообщение.
    fn promise(&self, to: Option<&str>) -> String {
        if let Some(to) = to {
            return format!("Ответит только {}", self.name(to));
        }
        let agents: Vec<&Person> = self.people.iter().filter(|person| person.agent && self.meeting.members.contains(&person.id)).collect();
        match (agents.as_slice(), self.name(&self.meeting.chair)) {
            ([], _) => "Среди участников нет агентов".to_owned(),
            ([one], _) => format!("Ответит {}", one.name),
            (_, "") => "Каждый ответит по одному разу".to_owned(),
            (_, chair) => format!("Обсудят все, итог подведёт {chair}"),
        }
    }
}

/// Рисует Совещание или выбор его состава. `false` — открыто что-то другое.
pub fn show(app: &mut PolygramApp, ui: &mut Ui) -> bool {
    if app.sidebar.meeting_draft.is_some() {
        show_draft(app, ui);
        return true;
    }
    let Some(meeting) = app.sidebar.selected_tree.as_ref().and_then(|id| app.sidebar.meetings.get(id)).cloned() else {
        return false;
    };
    let id = meeting.id.clone();
    if let Some(text) = app.voice.take_dictated(&id) {
        composer::insert_dictated(ui.ctx(), &mut app.sidebar, &id, &text);
    }
    composer::show_dictated(ui.ctx(), &mut app.sidebar, &id, app.voice.dictated_so_far(&id));
    // Помощник загружается секунды: первое нажатие «Диктовать» должно сразу включить микрофон.
    app.voice.prepare_text_helper();
    let busy = meeting.round.is_some() || app.in_meeting_call(&id) || app.voice.dictating();
    if busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(if app.in_meeting_call(&id) { 50 } else { 100 }));
    }
    if !app.sidebar.is_shown() {
        return true;
    }
    let view = view(app, meeting);
    let mut pressed = Pressed::default();
    panel(ui, &mut app.sidebar, |ui, state| {
        render_top(ui, state, &view, &mut pressed);
        if view.call.is_some() {
            render_call(ui, &view, &mut pressed);
        } else {
            render_talk(ui, state, &view, &mut pressed);
        }
    });
    apply(app, ui, &id, pressed);
    true
}

fn view(app: &PolygramApp, meeting: Meeting) -> View {
    let people = meeting.people().into_iter().filter_map(|id| {
        Some(Person { name: app.person_name(&id)?, agent: app.is_agent(&id), voice: app.voice_title(&id), id })
    });
    let people: Vec<Person> = people.collect();
    let agents = people.iter().filter(|person| person.agent).filter_map(|person| app.meeting_target(&person.id)).collect();
    let (activity, partial) = app.meeting_progress(&meeting.id);
    let call = app.meetings.call.as_ref().filter(|call| call.id == meeting.id).map(|call| {
        let speaking = call.speaking();
        let line = speaking.and_then(|(_, line)| meeting.messages.iter().rfind(|other| other.id == line));
        CallView {
            speaker: speaking.map(|(node, _)| node.to_owned()),
            text: line.map(|line| line.text.clone()).unwrap_or_default(),
            level: call.report.voice_level,
            muted: call.muted,
            hearing: call.report.hearing,
            ready: call.report.state == "listening",
        }
    });
    let error = app.meetings.call_error.as_ref().filter(|(id, _)| *id == meeting.id).map(|(_, error)| error.clone());
    View {
        activity,
        partial,
        question: app.meeting_question(&meeting.id),
        call,
        call_error: error,
        voice: app.voice.panel_data(&meeting.id, false),
        people,
        agents,
        meeting,
    }
}

fn apply(app: &mut PolygramApp, ui: &Ui, id: &str, pressed: Pressed) {
    if let Some(chair) = pressed.chair {
        app.set_chair(id, chair);
    }
    if let Some(node) = pressed.invite {
        app.invite(id, &node);
    }
    if pressed.members {
        app.sidebar.pick_meeting(Some(id));
    }
    if pressed.ring {
        app.start_meeting_call(id);
    }
    if pressed.stop {
        app.stop_round(id);
        crate::app::persistence::save_now(app);
    }
    if pressed.dictate {
        app.voice.toggle_dictation(id);
    }
    if pressed.close_notice {
        app.voice.close_dictation_notice();
    }
    if pressed.close_error {
        app.meetings.call_error = None;
    }
    if pressed.mute {
        app.mute_meeting();
    }
    if pressed.hang_up {
        app.end_meeting_call();
    }
    if pressed.send && !app.sidebar.composer.trim().is_empty() {
        let text = std::mem::take(&mut app.sidebar.composer);
        let to = app.sidebar.outgoing_target.take();
        match app.sidebar.reply_for.take() {
            Some(person) => app.answer_for_person(id, &person, &text),
            None => app.say_in_meeting(id, &text, to.as_deref()),
        }
    }
    if let Some(line) = pressed.approve {
        let who = app.user_shown();
        if let Err(error) = app.approve_summary(id, &line, &who) {
            app.meetings.call_error = Some((id.to_owned(), error));
        }
    }
    for action in pressed.widgets {
        app.execute_chat_action(action);
    }
    if let Some((link, author)) = pressed.link {
        app.follow_link(ui.ctx(), link, &author, None);
    }
}

pub(crate) fn plain_button(ui: &mut Ui, label: &str) -> bool {
    let text = RichText::new(label).font(style::medium(12.0)).color(style::TEXT_SECONDARY);
    let button = Button::new(text).fill(style::PAUSE_BG).stroke(Stroke::new(1.0, style::BORDER)).corner_radius(4.0);
    ui.add(button.min_size(Vec2::new(0.0, 28.0))).clicked()
}

/// Кнопка с иконкой: её назначение видно без чтения.
fn icon_button(ui: &mut Ui, icon: Lucide, label: &str) -> bool {
    let text = RichText::new(label).font(style::medium(12.0)).color(style::TEXT);
    let image = icon.color(style::TEXT).size(14.0).image();
    let button = Button::image_and_text(image, text).fill(style::PAUSE_BG).stroke(Stroke::new(1.0, style::BORDER_FOCUS)).corner_radius(4.0);
    ui.add(button.min_size(Vec2::new(0.0, 28.0))).clicked()
}

pub(crate) fn main_button(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let text = RichText::new(label).font(style::semibold(12.0)).color(DARK);
    ui.add_enabled(enabled, Button::new(text).fill(Color32::WHITE).corner_radius(4.0).min_size(Vec2::new(0.0, 28.0))).clicked()
}

fn note(ui: &mut Ui, value: &str) {
    ui.add(Label::new(RichText::new(value).font(style::regular(12.5)).color(style::TEXT_MUTED)).wrap());
}

fn render_top(ui: &mut Ui, state: &mut SidebarState, view: &View, pressed: &mut Pressed) {
    let top = Frame::new().inner_margin(Margin { left: 16, top: 14, right: 16, bottom: 12 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        let buttons = view.call.is_none();
        let members = format!("Участники: {}", view.meeting.members.len());
        let wide = ui.available_width() > WIDE;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
        let tree = if state.tree_hidden { ("panel-left-open", "Показать боковую панель") } else { ("panel-left-close", "Скрыть") };
        let (tree_width, toggled) = header_button(ui, rect.left_top(), tree.0, tree.1, false);
        state.tree_hidden ^= toggled;
        let full = if state.full { ("minimize-2", "Вернуть карту") } else { ("maximize-2", "На весь экран") };
        let mut right = rect.right() - 26.0;
        if header_button(ui, egui::pos2(right, rect.top()), full.0, full.1, false).1 {
            state.full = !state.full;
            state.pinned = true;
        }
        if buttons && wide {
            let area = Rect::from_min_max(egui::pos2(right - 290.0, rect.top()), egui::pos2(right - 8.0, rect.bottom()));
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
            pressed.ring = icon_button(&mut row, Lucide::Phone, "Звонок");
            pressed.members = icon_button(&mut row, Lucide::UserPlus, &members);
            right = row.min_rect().left();
        }
        let icon = Rect::from_center_size(egui::pos2(rect.left() + tree_width + 16.0, rect.center().y), Vec2::splat(16.0));
        style::paint_icon(ui, icon, "users", style::TEXT_SECONDARY);
        let title = Rect::from_min_max(egui::pos2(icon.right() + 8.0, rect.top()), egui::pos2(right - 10.0, rect.bottom()));
        text::paint_single_line(ui, title, &view.meeting.topic, style::semibold(14.0), style::TEXT);
        if !buttons {
            return;
        }
        if !wide {
            ui.horizontal(|ui| {
                pressed.members = icon_button(ui, Lucide::UserPlus, &members);
                pressed.ring = icon_button(ui, Lucide::Phone, "Звонок");
            });
        }
        let (speaker, next) = (view.speaker(), view.next());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for person in &view.people {
                let id = Some(person.id.as_str());
                let role = if speaker == id {
                    "говорит"
                } else if next == id {
                    "следующий"
                } else if view.meeting.chair == person.id {
                    "ведёт"
                } else if view.meeting.waits_for(&person.id) {
                    "ждём ответа"
                } else if !person.agent {
                    "человек"
                } else {
                    ""
                };
                chip(ui, &person.name, role, speaker == id);
            }
        });
        if view.meeting.is_fresh() && view.meeting.members.len() > 1 {
            ui.horizontal(|ui| {
                note(ui, "Порядок ведёт");
                let names: Vec<_> = view.people.iter().map(|person| (person.id.clone(), person.name.clone(), person.agent)).collect();
                let mut chair = view.meeting.chair.clone();
                chair_choice(ui, &mut chair, &names, 220.0);
                pressed.chair = Some(chair).filter(|chair| *chair != view.meeting.chair);
            });
        }
    });
    style::bottom_border(ui, top.response.rect);
}

fn chip(ui: &mut Ui, name: &str, role: &str, on: bool) {
    let (fill, border, color, muted) = if on {
        (Color32::WHITE, Color32::WHITE, DARK, DARK_MUTED)
    } else {
        (style::INPUT_BG, style::BORDER, style::TEXT_SECONDARY, style::TEXT_MUTED)
    };
    let mut job = egui::text::LayoutJob::default();
    let font = if on { style::semibold(12.0) } else { style::regular(12.0) };
    job.append(name, 0.0, egui::TextFormat::simple(font, color));
    if !role.is_empty() {
        job.append(role, 5.0, egui::TextFormat::simple(style::regular(12.0), muted));
    }
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let (rect, _) = ui.allocate_exact_size(galley.size() + Vec2::new(18.0, 9.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(4), fill, Stroke::new(1.0, border), StrokeKind::Inside);
    ui.painter().galley(rect.min + Vec2::new(9.0, 4.5), galley, color);
}

fn render_talk(ui: &mut Ui, state: &mut SidebarState, view: &View, pressed: &mut Pressed) {
    let state_line = view.state_line();
    let extra = [
        state.reply_for.is_some(),
        state.outgoing_target.is_some(),
        view.call_error.is_some(),
        !view.voice.dictation_notice.is_empty(),
        state.dropped_node.is_some(),
    ];
    let extra = extra.into_iter().filter(|shown| *shown).count() as f32 * 28.0;
    let top = ui.cursor().top();
    let below = 136.0 + extra + if state_line.is_some() { 45.0 } else { 0.0 };
    let height = (ui.available_height() - below).max(0.0);
    ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
        ScrollArea::vertical().id_salt(("meeting", &view.meeting.id)).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            column(ui, COLUMN, |ui| {
                Frame::new().inner_margin(Margin { left: 16, top: 12, right: 16, bottom: 8 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if !view.meeting.description.is_empty() {
                        note(ui, &view.meeting.description);
                        ui.add_space(10.0);
                    }
                    if view.meeting.messages.is_empty() {
                        note(ui, "Напишите вопрос, участники обсудят его здесь.");
                    }
                    for (index, line) in view.meeting.messages.iter().enumerate() {
                        render_line(ui, state, view, index, line, pressed);
                    }
                    if let Some((node, text, widgets)) = &view.question {
                        said(ui, state, view.name(node), node, text, widgets, false, pressed);
                    } else if let (Some(partial), Some(node)) = (&view.partial, view.speaker()) {
                        said(ui, state, view.name(node), node, partial, &[], false, pressed);
                    }
                });
            });
        });
    });
    take_dragged(ui, state, top, view);
    if let Some(line) = state_line {
        let bar = Frame::new().inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
            column(ui, COLUMN, |ui| {
                ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 28.0), Layout::right_to_left(Align::Center), |ui| {
                    if view.meeting.round.is_some() {
                        pressed.stop = plain_button(ui, "Остановить");
                    }
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
                    text::paint_single_line(ui, rect, &line, style::regular(12.5), style::TEXT_SECONDARY);
                });
            });
        });
        ui.painter().hline(bar.response.rect.x_range(), bar.response.rect.top(), Stroke::new(1.0, style::SECTION_BORDER));
    }
    column(ui, COLUMN, |ui| render_composer(ui, state, view, pressed));
}

/// Отдел или Процесс перетащили из древа в разговор: дальше человек выбирает, что с ним сделать.
fn take_dragged(ui: &mut Ui, state: &mut SidebarState, top: f32, view: &View) {
    let area = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.max_rect().bottom());
    let over = egui::DragAndDrop::has_payload_of_type::<Dragged>(ui.ctx()) && ui.rect_contains_pointer(area);
    if !over {
        return;
    }
    ui.painter().rect_stroke(area.shrink(3.0), CornerRadius::same(6), Stroke::new(1.0, style::TEXT_SECONDARY), StrokeKind::Inside);
    if ui.input(|input| input.pointer.any_released()) {
        if let Some(node) = egui::DragAndDrop::take_payload::<Dragged>(ui.ctx()) {
            // Участника добавлять незачем, его только упоминают.
            if view.meeting.members.contains(&node.id) {
                mention(ui, state, &view.meeting.id, &node);
            } else {
                state.dropped_node = Some((*node).clone());
            }
        }
    }
}

fn mention(ui: &Ui, state: &mut SidebarState, meeting: &str, node: &Dragged) {
    composer::insert_text(ui.ctx(), state, meeting, &format!("«{}» #{} ", node.name, node.id));
}

/// Реплика участника: имя, текст, вложения и кнопки.
fn said(
    ui: &mut Ui,
    state: &mut SidebarState,
    title: &str,
    author: &str,
    value: &str,
    widgets: &[ChatWidget],
    summary: bool,
    pressed: &mut Pressed,
) {
    let user = author == USER_ROOT_ID;
    let layout = if user { Layout::right_to_left(Align::Min) } else { Layout::left_to_right(Align::Min) };
    ui.with_layout(layout, |ui| {
        ui.set_max_width(ui.available_width() * if summary { 1.0 } else { 0.86 });
        let frame = if summary {
            chat::bubble(true).stroke(Stroke::new(1.0, style::BORDER_FOCUS))
        } else {
            chat::bubble(user)
        };
        frame.show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                if summary {
                    ui.set_width(ui.available_width());
                }
                if !user || title.starts_with("Только для") {
                    ui.label(RichText::new(title).font(style::medium(11.0)).color(style::TEXT_MUTED));
                    ui.add_space(2.0);
                }
                let color = if user { style::TEXT } else { style::AGENT_TEXT };
                if let Some(link) = markdown::render(ui, value, color, markdown::TEXT_SIZE, &mut |_, _| false) {
                    pressed.link = Some((link, author.to_owned()));
                }
                for (index, widget) in widgets.iter().enumerate() {
                    let id = format!("meeting:{author}:{}:{index}", value.len());
                    chat::render_widget(ui, state, author, &id, widget, &mut pressed.widgets);
                }
            });
        });
    });
}

/// Задачи итога и кнопка, после которой они появляются у исполнителей.
fn render_decision(ui: &mut Ui, view: &View, line: &Line, pressed: &mut Pressed) {
    ui.add_space(6.0);
    for task in &line.tasks {
        let due = if task.due.is_empty() { "без срока".to_owned() } else { format!("до {}", shown_date(&task.due)) };
        ui.add(egui::Label::new(RichText::new(&task.title).font(style::regular(13.0)).color(style::TEXT)).wrap());
        ui.label(RichText::new(format!("{} · {due}", task.name)).font(style::regular(11.0)).color(style::TEXT_MUTED));
        ui.add_space(6.0);
    }
    if !line.approved.is_empty() {
        let text = if line.tasks.is_empty() { format!("Утверждено: {}", line.approved) } else { format!("Утверждено: {}. Задачи у исполнителей", line.approved) };
        ui.label(RichText::new(text).font(style::regular(11.0)).color(style::TEXT_MUTED));
    } else if view.meeting.proposal().is_some_and(|last| last.id == line.id) {
        let label = if line.tasks.is_empty() { "Утвердить" } else { "Утвердить и раздать задачи" };
        if main_button(ui, label, true) {
            pressed.approve = Some(line.id.clone());
        }
    }
}

fn shown_date(due: &str) -> String {
    chrono::NaiveDate::parse_from_str(due, "%Y-%m-%d").map_or_else(|_| due.to_owned(), |date| date.format("%d.%m.%Y").to_string())
}

fn render_line(ui: &mut Ui, state: &mut SidebarState, view: &View, index: usize, line: &Line, pressed: &mut Pressed) {
    let user = line.author == USER_ROOT_ID;
    let top = ui.cursor().top();
    ui.push_id(&line.id, |ui| match line.kind {
        LineKind::Speech => {
            let to = view.name(&line.to);
            let title = if to.is_empty() { line.name.clone() } else { format!("Только для: {to}") };
            said(ui, state, &title, &line.author, &line.text, &line.widgets, false, pressed);
        }
        LineKind::Summary => {
            said(ui, state, &format!("{}, итог", line.name), &line.author, &line.text, &line.widgets, true, pressed);
            render_decision(ui, view, line, pressed);
        }
        LineKind::Failed => {
            let text = if line.text.is_empty() { "Не ответил" } else { &line.text };
            said(ui, state, &line.name, &line.author, text, &[], false, pressed);
        }
        LineKind::Waiting => {
            said(ui, state, &line.name, &line.author, "Ждём ответа человека", &[], false, pressed);
            let answered = view.meeting.messages[index + 1..].iter().any(|later| later.author == line.author);
            if !answered && state.reply_for.as_deref() != Some(&line.author) {
                ui.add_space(4.0);
                if ui.small_button("Вписать ответ").clicked() {
                    state.reply_for = Some(line.author.clone());
                    let input = composer::input_id(&view.meeting.id);
                    ui.memory_mut(|memory| memory.request_focus(input));
                }
            }
        }
    });
    let (meta, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
    if ui.rect_contains_pointer(Rect::from_min_max(egui::pos2(meta.left(), top), meta.max)) && line.kind != LineKind::Waiting {
        let layout = if user { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(meta).layout(layout));
        row.label(RichText::new(chat::short_time(&line.time)).font(style::mono(10.0)).color(style::TEXT_DIM)).on_hover_text(&line.time);
        if chat::meta_icon(&mut row, egui_lucide::Lucide::Copy, "Скопировать сообщение").clicked() {
            row.ctx().copy_text(line.text.clone());
        }
    }
}

fn render_composer(ui: &mut Ui, state: &mut SidebarState, view: &View, pressed: &mut Pressed) {
    let input_id = composer::input_id(&view.meeting.id);
    // Участника могли убрать, пока сообщение набирали.
    state.outgoing_target = state.outgoing_target.take().filter(|id| view.agents.iter().any(|agent| agent.id == *id));
    state.reply_for = state.reply_for.take().filter(|id| !view.name(id).is_empty());
    let answering = state.reply_for.is_some();
    let key_moved = !answering && composer::handle_mention_keys(ui, state, input_id, &view.agents);
    Frame::new().inner_margin(Margin { left: 14, top: 10, right: 14, bottom: 24 }).show(ui, |ui| {
        let frame = Frame::new()
            .fill(style::INPUT_BG)
            .stroke(Stroke::new(1.0, style::BORDER))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(10, 8));
        let shown = frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if let Some(person) = state.reply_for.clone() {
                if composer::extra_row(ui, &format!("Ответ от имени: {}", view.name(&person)), "Отмена") {
                    state.reply_for = None;
                }
            }
            if let Some(to) = state.outgoing_target.clone() {
                if composer::extra_row(ui, &format!("Кому: {}", view.name(&to)), "Отмена") {
                    state.outgoing_target = None;
                }
            }
            if let Some(node) = state.dropped_node.clone() {
                ui.horizontal(|ui| {
                    if ui.small_button("Добавить в участники").clicked() {
                        pressed.invite = Some(node.id.clone());
                        state.dropped_node = None;
                    }
                    if ui.small_button("Упомянуть").clicked() {
                        state.dropped_node = None;
                        mention(ui, state, &view.meeting.id, &node);
                    }
                    if ui.small_button("Отмена").clicked() {
                        state.dropped_node = None;
                    }
                    ui.add(Label::new(RichText::new(&node.name).font(style::regular(12.0)).color(style::TEXT_MUTED)).truncate());
                });
            }
            if let Some(error) = &view.call_error {
                pressed.close_error = composer::extra_row(ui, error, "Закрыть");
            }
            if !view.voice.dictation_notice.is_empty() {
                pressed.close_notice = composer::extra_row(ui, &view.voice.dictation_notice, "Закрыть");
            }
            let input = ui
                .allocate_ui_with_layout(Vec2::new(ui.available_width(), 44.0), Layout::right_to_left(Align::Min), |ui| {
                    pressed.dictate = composer::dictation_button(ui, &view.voice);
                    let listening = view.voice.dictation == crate::app::voice::DictationStep::Listening;
                    let hint = if listening { "Говорите…" } else { "Сообщение" };
                    ui.add_sized(
                        Vec2::new(ui.available_width(), 44.0),
                        TextEdit::multiline(&mut state.composer)
                                        .return_key(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, Key::Enter))
                            .id(input_id)
                            .frame(Frame::NONE)
                            .font(style::regular(12.5))
                            .text_color(style::TEXT)
                            .hint_text(RichText::new(hint).font(style::regular(12.5)).color(style::TEXT_DIM)),
                    )
                })
                .inner;
            if input.changed() {
                state.mention_index = 0;
            }
            pressed.send = input.has_focus() && ui.input(|event| event.key_pressed(Key::Enter) && !event.modifiers.shift);
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 28.0), Layout::right_to_left(Align::Center), |ui| {
                pressed.send |= main_button(ui, "Отправить", true);
                let promise = if answering { "Участники услышат этот ответ".to_owned() } else { view.promise(state.outgoing_target.as_deref()) };
                let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
                text::paint_single_line(ui, rect, &promise, style::regular(12.0), style::TEXT_MUTED);
                response.on_hover_text(promise);
            });
            input
        });
        if shown.inner.has_focus() {
            let stroke = Stroke::new(1.0, style::BORDER_FOCUS);
            ui.painter().rect_stroke(shown.response.rect, CornerRadius::same(6), stroke, StrokeKind::Inside);
        }
        if !answering {
            composer::show_mention_menu(ui, state, input_id, &view.agents, shown.response.rect, key_moved);
        }
    });
}

fn render_call(ui: &mut Ui, view: &View, pressed: &mut Pressed) {
    let Some(call) = &view.call else { return };
    let height = (ui.available_height() - 61.0).max(0.0);
    ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
        ScrollArea::vertical().id_salt("meeting_call").auto_shrink([false, false]).show(ui, |ui| {
            column(ui, COLUMN, |ui| {
                Frame::new().inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
                    for person in &view.people {
                        let on = call.speaker.as_deref() == Some(&person.id);
                        let row = ui.scope(|ui| voice_row(ui, person, on.then_some(call))).response.rect;
                        ui.painter().hline(row.x_range(), row.bottom() + 1.0, Stroke::new(1.0, style::SECTION_BORDER));
                    }
                });
            });
        });
    });
    let bar = Frame::new().inner_margin(Margin::symmetric(16, 16)).show(ui, |ui| {
        column(ui, COLUMN, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                pressed.mute = plain_button(ui, if call.muted { "Включить микрофон" } else { "Выключить микрофон" });
                pressed.hang_up = plain_button(ui, "Завершить");
                let state = match call {
                    CallView { ready: false, .. } => "Соединяю…",
                    CallView { muted: true, .. } => "Микрофон выключен",
                    CallView { hearing: true, .. } => "Слушаю Вас",
                    CallView { speaker: None, .. } if view.meeting.round.is_some() => "Думают…",
                    CallView { speaker: None, .. } => "Говори",
                    _ => "",
                };
                note(ui, state);
            });
        });
    });
    ui.painter().hline(bar.response.rect.x_range(), bar.response.rect.top(), Stroke::new(1.0, style::SECTION_BORDER));
}

/// Строка звонка: громкость, имя, голос и слова говорящего.
fn voice_row(ui: &mut Ui, person: &Person, call: Option<&CallView>) {
    ui.add_space(12.0);
    let on = call.is_some();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
    let level = call.map_or(0.0, |call| call.level.clamp(0.0, 1.0));
    for (index, share) in [0.7, 1.0, 0.8].into_iter().enumerate() {
        let height = 5.0 + 19.0 * level * share;
        let center = egui::pos2(rect.left() + 4.0 + index as f32 * 7.0, rect.center().y);
        let bar = Rect::from_center_size(center, Vec2::new(4.0, height));
        ui.painter().rect_filled(bar, CornerRadius::same(2), if on { Color32::WHITE } else { style::BORDER_FOCUS });
    }
    let voice = if person.agent { person.voice } else { "человек, ответит текстом" };
    let width = ui.fonts_mut(|fonts| fonts.layout_no_wrap(voice.to_owned(), style::regular(12.0), style::TEXT).size().x);
    let middle = (rect.right() - width - 8.0).max(rect.left() + 34.0);
    let name = Rect::from_min_max(egui::pos2(rect.left() + 34.0, rect.top()), egui::pos2(middle, rect.bottom()));
    let (font, color) = if on { (style::semibold(13.0), style::TEXT) } else { (style::medium(13.0), style::TEXT_SECONDARY) };
    text::paint_single_line(ui, name, &person.name, font, color);
    text::paint_single_line_right(ui, rect.with_min_x(middle), voice, style::regular(12.0), style::TEXT_MUTED);
    if let Some(call) = call.filter(|call| !call.text.is_empty()) {
        ui.horizontal(|ui| {
            ui.add_space(34.0);
            ui.add(Label::new(RichText::new(&call.text).font(style::regular(12.5)).color(style::TEXT)).wrap());
        });
    }
    ui.add_space(10.0);
}

fn show_draft(app: &mut PolygramApp, ui: &mut Ui) {
    let Some(mut draft) = app.sidebar.meeting_draft.take() else { return };
    let refusal = app.draft_refusal(&draft);
    let names: Vec<(String, String, bool)> =
        draft.members.iter().filter_map(|id| Some((id.clone(), app.person_name(id)?, app.is_agent(id)))).collect();
    let nodes: Vec<SidebarTarget> = app.canvas.objects.iter().filter_map(SidebarTarget::from_object).collect();
    let mut answer = None;
    panel(ui, &mut app.sidebar, |ui, _| {
        column(ui, COLUMN, |ui| {
            Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let title = if draft.id.is_some() { "Участники" } else { "Новое совещание" };
                ui.label(RichText::new(title).font(style::semibold(14.0)).color(style::TEXT));
                ui.add_space(6.0);
                note(ui, "Тема");
                let topic = TextEdit::singleline(&mut draft.topic).hint_text("Например: бюджет на январь");
                ui.add(topic.desired_width(f32::INFINITY));
                ui.add_space(6.0);
                note(ui, "Описание");
                let about = TextEdit::multiline(&mut draft.description).hint_text("Что обсудить и что должно получиться");
                ui.add(about.desired_rows(3).desired_width(f32::INFINITY));
                ui.add_space(6.0);
                note(ui, &format!("Участники: {}. Отметьте их здесь или в древе.", names.len()));
                choose_members(ui, &mut draft, &nodes);
                ui.add_space(6.0);
                note(ui, "Порядок ведёт");
                let width = ui.available_width();
                chair_choice(ui, &mut draft.chair, &names, width);
                note(ui, "Ведущий даёт слово по очереди, останавливает спор, когда он пошёл по кругу, и подводит итог.");
                if let Some(refusal) = &refusal {
                    ui.label(RichText::new(refusal).font(style::regular(12.5)).color(style::TEXT));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = if draft.id.is_some() { "Готово" } else { "Начать" };
                    if main_button(ui, label, !names.is_empty() && refusal.is_none()) {
                        answer = Some(true);
                    }
                    if plain_button(ui, "Отмена") {
                        answer = Some(false);
                    }
                });
            });
        });
    });
    if answer != Some(false) {
        app.sidebar.meeting_draft = Some(draft);
    }
    if answer == Some(true) {
        app.save_draft();
    }
}

/// Список Отделов и Процессов с поиском: отмеченные всегда сверху.
fn choose_members(ui: &mut Ui, draft: &mut Draft, nodes: &[SidebarTarget]) {
    ui.add(TextEdit::singleline(&mut draft.search).hint_text("Найти по названию или номеру").desired_width(f32::INFINITY));
    let query = draft.search.trim().trim_start_matches('#').to_lowercase();
    let fits = |node: &&SidebarTarget| node.name.to_lowercase().contains(&query) || node.id.starts_with(&query);
    let (mut shown, rest): (Vec<_>, Vec<_>) = nodes.iter().partition(|node| draft.members.contains(&node.id));
    shown.extend(rest.into_iter().filter(fits));
    ScrollArea::vertical().id_salt("meeting_members").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for node in shown {
            let mut on = draft.members.contains(&node.id);
            let label = RichText::new(format!("{}  #{}", node.name, node.id)).font(style::regular(13.0));
            if ui.checkbox(&mut on, label).changed() {
                draft.members.retain(|id| *id != node.id);
                if on {
                    draft.members.push(node.id.clone());
                }
            }
        }
    });
}

fn chair_choice(ui: &mut Ui, chair: &mut String, names: &[(String, String, bool)], width: f32) {
    const NOBODY: &str = "Никто, по одному ответу";
    let agents = names.iter().filter(|(id, _, agent)| *agent && id != AGENT_ROOT_ID).map(|(id, name, _)| (id.as_str(), name.as_str()));
    let choice: Vec<(&str, &str)> = [(AGENT_ROOT_ID, "Поли")].into_iter().chain(agents).chain([("", NOBODY)]).collect();
    // Ведущего убрали из участников.
    if !choice.iter().any(|(id, _)| *id == chair.as_str()) {
        *chair = AGENT_ROOT_ID.to_owned();
    }
    let shown = choice.iter().find(|(id, _)| *id == chair.as_str()).map_or(NOBODY, |(_, name)| name);
    ComboBox::from_id_salt("meeting_chair").width(width).selected_text(shown).show_ui(ui, |ui| {
        for (id, name) in &choice {
            ui.selectable_value(chair, (*id).to_owned(), *name);
        }
    });
}

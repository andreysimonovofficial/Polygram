//! Экран Совещания: состав, переписка участников и общий звонок.

use egui::{
    Align, Color32, CornerRadius, Frame, Key, Label, Layout, Margin, Rect, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};

use egui_lucide::Lucide;

use super::{
    chat, composer, markdown,
    model::{SidebarTarget, AGENT_ROOT_ID, USER_ROOT_ID},
    process::{column, header_button, panel, COLUMN},
    state::{ChatAction, ChatWidget, Dragged, SidebarState},
    style, text,
};
use crate::app::controls::{self, main_button, plain_button};
use crate::app::{
    meetings::{Draft, Line, LineKind, Meeting, Part},
    voice::VoicePanelData,
    PolygramApp,
};

mod header;
use header::*;
mod lines;
use lines::*;
mod input;
use input::*;
mod call_view;
use call_view::*;
mod draft_view;
use draft_view::*;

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
    archive: bool,
    delete: bool,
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
        self.people
            .iter()
            .find(|person| person.id == id)
            .map_or("", |person| &person.name)
    }

    /// Чьи слова сейчас звучат или готовятся.
    fn speaker(&self) -> Option<&str> {
        let turn = self
            .meeting
            .round
            .as_ref()
            .and_then(|round| round.turn.as_ref())
            .map(|turn| turn.node.as_str());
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
            return Some(format!(
                "Обсуждение идёт на компьютере {}",
                self.meeting.device
            ));
        }
        let round = self.meeting.round.as_ref()?;
        let Some(turn) = &round.turn else {
            return Some("Обсуждение начинается…".to_owned());
        };
        let name = self.name(&turn.node);
        if self.question.is_some() {
            return Some(format!("{name} ждёт Вашего разрешения"));
        }
        let waits = self
            .activity
            .as_deref()
            .filter(|activity| activity.contains("ждёт"));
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
        let agents: Vec<&Person> = self
            .people
            .iter()
            .filter(|person| person.agent && self.meeting.members.contains(&person.id))
            .collect();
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
    let Some(meeting) = app
        .sidebar
        .selected_tree
        .as_ref()
        .and_then(|id| app.sidebar.meetings.get(id))
        .cloned()
    else {
        return false;
    };
    let id = meeting.id.clone();
    if let Some(text) = app.voice.take_dictated(&id) {
        composer::insert_dictated(ui.ctx(), &mut app.sidebar, &id, &text);
    }
    composer::show_dictated(
        ui.ctx(),
        &mut app.sidebar,
        &id,
        app.voice.dictated_so_far(&id),
    );
    // Помощник загружается секунды: первое нажатие «Диктовать» должно сразу включить микрофон.
    app.voice.prepare_text_helper();
    let busy = meeting.round.is_some() || app.in_meeting_call(&id) || app.voice.dictating();
    if busy {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(
                if app.in_meeting_call(&id) { 50 } else { 100 },
            ));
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
        Some(Person {
            name: app.person_name(&id)?,
            agent: app.is_agent(&id),
            voice: app.voice_title(&id),
            id,
        })
    });
    let people: Vec<Person> = people.collect();
    let agents = people
        .iter()
        .filter(|person| person.agent)
        .filter_map(|person| app.meeting_target(&person.id))
        .collect();
    let (activity, partial) = app.meeting_progress(&meeting.id);
    let call = app
        .meetings
        .call
        .as_ref()
        .filter(|call| call.id == meeting.id)
        .map(|call| {
            let speaking = call.speaking();
            CallView {
                speaker: speaking.map(|(node, _)| node.to_owned()),
                text: speaking
                    .map(|(_, text)| text.to_owned())
                    .unwrap_or_default(),
                level: call.report.voice_level,
                muted: call.muted,
                hearing: call.report.hearing,
                ready: call.report.state == "listening",
            }
        });
    let error = app
        .meetings
        .call_error
        .as_ref()
        .filter(|(id, _)| *id == meeting.id)
        .map(|(_, error)| error.clone());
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
    if pressed.delete {
        app.delete_meeting(id);
        return;
    }
    if pressed.archive {
        let archived = app
            .sidebar
            .meetings
            .get(id)
            .is_some_and(|meeting| meeting.archived);
        app.archive_meeting(id, !archived);
    }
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

fn note(ui: &mut Ui, value: &str) {
    ui.add(
        Label::new(
            RichText::new(value)
                .font(style::regular(12.0))
                .color(style::TEXT_MUTED),
        )
        .wrap(),
    );
}

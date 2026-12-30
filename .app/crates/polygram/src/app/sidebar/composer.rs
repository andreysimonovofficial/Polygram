//! Поле ввода выбранного чата: текст, файлы, получатель через «@» и кнопки.

use egui::{
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
    Align, Context, CornerRadius, Frame, Id, Key, Layout, Margin, Modifiers, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use super::{
    mention::{self, Mention},
    model::{SidebarTarget, SidebarTargetKind},
    state::{ChatAction, NodeEntityKind, SidebarState},
    style, text,
};
use egui_lucide::Lucide;

use crate::app::controls;
use crate::app::voice::{DictationStep, VoicePanelData};

/// Высота без строк получателя и вложений.
pub(super) const BASE_HEIGHT: f32 = 92.0 + INPUT;
/// Четыре строки текста; длиннее прокручивается внутри поля, кнопки остаются на месте.
const INPUT: f32 = 68.0;
const EXTRA_ROW: f32 = 24.0;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ComposerAction {
    pub send: bool,
    pub attach_files: bool,
    pub human_reply: bool,
    pub talk: bool,
    /// Начать или закончить голосовой ввод.
    pub dictate: bool,
    pub close_dictation_notice: bool,
    /// Кнопка паузы стоит в шапке чата.
    pub pause: bool,
    pub description_save: Option<(String, String)>,
    pub widget_actions: Vec<ChatAction>,
    /// Переход в исходную сессию другого чата.
    pub open_session: Option<super::sessions::SessionLink>,
    /// Кнопка в расходе сессии.
    pub usage: Option<super::usage_panel::Press>,
}

/// Возвращает высоту composer вместе со строками получателя и вложений, когда они есть.
pub fn composer_height(state: &SidebarState, voice_data: &VoicePanelData) -> f32 {
    let extra = usize::from(state.outgoing_target.is_some())
        + usize::from(!state.pending_attachments.is_empty())
        + usize::from(!voice_data.dictation_notice.is_empty());
    BASE_HEIGHT + extra as f32 * (EXTRA_ROW + 8.0)
}

/// Поле ввода выбранного чата.
pub fn input_id(target_id: &str) -> Id {
    Id::new(("workspace_composer_input", target_id))
}

/// «Диктовать» начинает запись, второе нажатие превращает её в текст. Пока запись идёт, рядом стоит слово.
pub(super) fn dictation_button(ui: &mut Ui, voice_data: &VoicePanelData) -> bool {
    let (status, enabled, hint) = match voice_data.dictation {
        DictationStep::Starting => (Some("Включаю…"), false, "Включаю микрофон"),
        DictationStep::Listening => (
            Some("Говорите…"),
            true,
            "Закончить и превратить сказанное в текст",
        ),
        DictationStep::Writing => (Some("Пишу…"), false, "Превращаю сказанное в текст"),
        _ => (None, !voice_data.dictation_busy, "Диктовать"),
    };
    let button = ui
        .add_enabled_ui(enabled, |ui| controls::live(ui, Lucide::Mic, hint, status))
        .inner;
    let off = if status.is_some() {
        hint
    } else {
        "Идёт звонок, микрофон занят. Завершите звонок, чтобы диктовать"
    };
    button.on_disabled_hover_text(off).clicked()
}

/// Показывает слова диктовки прямо в поле, пока человек говорит. Каждый раз заменяет прежние.
pub fn show_dictated(ctx: &Context, state: &mut SidebarState, target_id: &str, words: &str) {
    if words.is_empty()
        || state
            .dictating
            .as_ref()
            .is_some_and(|(target, shown)| target == target_id && shown == words)
    {
        return;
    }
    forget_dictated(state, target_id);
    insert_text(ctx, state, target_id, words);
    state.dictating = Some((target_id.to_owned(), words.to_owned()));
}

/// Убирает предварительные слова. Если человек их уже поправил, они остаются.
pub fn forget_dictated(state: &mut SidebarState, target_id: &str) {
    if let Some((_, shown)) = state.dictating.take_if(|(target, _)| target == target_id) {
        if let Some(own) = state.composer.strip_suffix(&shown) {
            state.composer = own.to_owned();
        }
    }
}

/// Заменяет предварительные слова распознанным текстом.
pub fn insert_dictated(ctx: &Context, state: &mut SidebarState, target_id: &str, text: &str) {
    forget_dictated(state, target_id);
    insert_text(ctx, state, target_id, text);
}

/// Добавляет текст к набранному и ставит курсор в конец.
pub fn insert_text(ctx: &Context, state: &mut SidebarState, target_id: &str, text: &str) {
    if !state.composer.is_empty() && !state.composer.ends_with(char::is_whitespace) {
        state.composer.push(' ');
    }
    state.composer.push_str(text);
    let id = input_id(target_id);
    let mut edit = TextEditState::load(ctx, id).unwrap_or_default();
    let end = CCursor::new(state.composer.chars().count());
    edit.cursor.set_char_range(Some(CCursorRange::one(end)));
    edit.store(ctx, id);
    ctx.memory_mut(|memory| memory.request_focus(id));
}

/// Строка над полем ввода с одним действием справа.
pub(super) fn extra_row(ui: &mut Ui, label: &str, action: &str) -> bool {
    let size = Vec2::new(ui.available_width(), EXTRA_ROW);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        let clicked = controls::low_button(ui, action);
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width().max(0.0), EXTRA_ROW),
            Sense::hover(),
        );
        text::paint_single_line(ui, rect, label, style::regular(12.0), style::TEXT_MUTED);
        clicked
    })
    .inner
}

/// Обращение под курсором, если получатель ещё не выбран и список не закрыт.
fn open_mention(ctx: &Context, state: &mut SidebarState, input_id: Id) -> Option<Mention> {
    let cursor = TextEditState::load(ctx, input_id)
        .and_then(|edit| edit.cursor.char_range())
        .map_or(usize::MAX, |range| range.primary.index.0);
    let mention = Mention::find(&state.composer, cursor);
    if mention.as_ref().map(|mention| mention.start) != state.mention_closed {
        state.mention_closed = None;
    }
    mention.filter(|_| state.outgoing_target.is_none() && state.mention_closed.is_none())
}

/// Выбирает получателя и убирает обращение из текста.
fn pick_recipient(
    ctx: &Context,
    state: &mut SidebarState,
    input_id: Id,
    start: usize,
    length: usize,
    recipient_id: String,
) {
    // Курсор остаётся на том же месте текста, даже если стоял дальше обращения.
    let mut edit = TextEditState::load(ctx, input_id).unwrap_or_default();
    let cursor = edit
        .cursor
        .char_range()
        .map_or(start, |range| range.primary.index.0)
        .saturating_sub(length)
        .max(start);
    state.composer = mention::cut(&state.composer, start, length);
    state.outgoing_target = Some(recipient_id);
    state.mention_index = 0;
    edit.cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(cursor))));
    edit.store(ctx, input_id);
    ctx.memory_mut(|memory| memory.request_focus(input_id));
    ctx.request_repaint();
}

/// Стрелки, Enter и Esc управляют открытым списком раньше самого поля ввода.
pub(super) fn handle_mention_keys(
    ui: &Ui,
    state: &mut SidebarState,
    input_id: Id,
    recipients: &[SidebarTarget],
) -> bool {
    let ctx = ui.ctx();
    let Some(mention) = open_mention(ctx, state, input_id) else {
        return false;
    };
    let found = mention.matches(recipients);
    if found.is_empty() {
        return false;
    }
    if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
        state.mention_closed = Some(mention.start);
        ctx.memory_mut(|memory| memory.request_focus(input_id));
        return false;
    }
    if !ctx.memory(|memory| memory.has_focus(input_id)) {
        return false;
    }
    let last = found.len() - 1;
    let (down, up, enter) = ctx.input_mut(|input| {
        (
            input.consume_key(Modifiers::NONE, Key::ArrowDown),
            input.consume_key(Modifiers::NONE, Key::ArrowUp),
            input.consume_key(Modifiers::NONE, Key::Enter),
        )
    });
    let index = state.mention_index.min(last);
    if enter {
        let id = found[index].id.clone();
        pick_recipient(ctx, state, input_id, mention.start, mention.length(), id);
        return false;
    }
    state.mention_index = match (down, up) {
        (true, false) => (index + 1).min(last),
        (false, true) => index.saturating_sub(1),
        _ => index,
    };
    down || up
}

/// Показывает список под «@» и принимает выбор мышью.
pub(super) fn show_mention_menu(
    ui: &Ui,
    state: &mut SidebarState,
    input_id: Id,
    recipients: &[SidebarTarget],
    composer: Rect,
    scroll_to_selected: bool,
) {
    let ctx = ui.ctx();
    let Some(mention) = open_mention(ctx, state, input_id) else {
        return;
    };
    if let Some((id, length)) = mention.completed(recipients) {
        pick_recipient(ctx, state, input_id, mention.start, length, id);
        return;
    }
    let found = mention.matches(recipients);
    // Без совпадений это обычный текст; но если писать некому вообще, об этом надо сказать.
    if found.is_empty() && !(recipients.is_empty() && mention.query.is_empty()) {
        return;
    }
    let selected = state.mention_index.min(found.len().saturating_sub(1));
    let menu = mention::show_menu(ui, composer, &found, selected, scroll_to_selected);
    if let Some(id) = menu.picked {
        pick_recipient(ctx, state, input_id, mention.start, mention.length(), id);
        return;
    }
    let outside = ctx.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|pos| !menu.rect.contains(pos) && !composer.contains(pos))
    });
    if outside {
        state.mention_closed = Some(mention.start);
    }
}

/// Поле текста сообщения. Enter отправляет, Shift+Enter начинает новую строку.
pub(super) fn message_field(ui: &mut Ui, text: &mut String, id: Id, hint: &str) -> Response {
    let area = egui::ScrollArea::vertical()
        .id_salt(("message", id))
        .max_height(INPUT)
        .min_scrolled_height(INPUT)
        .auto_shrink([false, false]);
    ui.allocate_ui(Vec2::new(ui.available_width(), INPUT), |ui| {
        area.show(ui, |ui| {
            ui.add(
                controls::bare_area(text)
                    .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                    .id(id)
                    .min_size(Vec2::new(0.0, INPUT))
                    .hint_text(
                        RichText::new(hint)
                            .font(style::regular(14.0))
                            .color(style::TEXT_DIM),
                    ),
            )
        })
        .inner
    })
    .inner
}

/// Возвращает действия composer наружу, где Поли получает реальный текстовый запрос.
pub fn render_composer(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
    recipients: &[SidebarTarget],
    voice_data: &VoicePanelData,
) -> ComposerAction {
    let entity = state.chat_entity(target);
    let reply = entity.reply_label();
    // Файл, перетащенный из Проводника, прикладывается к сообщению открытого чата.
    for file in ui.input(|input| input.raw.dropped_files.clone()) {
        let widget = crate::app::chat_actions::attachment(file.path());
        if !state.pending_attachments.contains(&widget) {
            state.pending_attachments.push(widget);
        }
    }
    // Связь или узел могли исчезнуть, пока сообщение набирали.
    let outgoing = state
        .outgoing_target
        .take()
        .and_then(|id| recipients.iter().find(|recipient| recipient.id == id));
    state.outgoing_target = outgoing.map(|recipient| recipient.id.clone());
    let input_id = input_id(&target.id);
    let key_moved = handle_mention_keys(ui, state, input_id, recipients);
    let mut close_dictation_notice = false;
    let wrap = Frame::new()
        .fill(style::BG)
        .inner_margin(Margin {
            left: 14,
            top: 10,
            right: 14,
            bottom: 24,
        })
        .show(ui, |ui| {
            let mut send = false;
            let composer = Frame::new()
                .fill(style::INPUT_BG)
                .stroke(Stroke::new(1.0, style::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin {
                    left: 10,
                    top: 8,
                    right: 10,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    if let Some(recipient) = outgoing {
                        let label = format!("Кому: {}", recipient.name);
                        if extra_row(ui, &label, "Отмена") {
                            state.outgoing_target = None;
                            ui.ctx().request_repaint();
                        }
                    }
                    if !state.pending_attachments.is_empty() {
                        super::attach::chips(ui, state, EXTRA_ROW);
                    }
                    if !voice_data.dictation_notice.is_empty() {
                        close_dictation_notice =
                            extra_row(ui, &voice_data.dictation_notice, "Закрыть");
                    }
                    let hint = match outgoing {
                        _ if voice_data.dictation == DictationStep::Listening => {
                            "Говорите…".to_owned()
                        }
                        Some(recipient) if recipient.kind == SidebarTargetKind::Department => {
                            format!("Написать отделу «{}»...", recipient.name)
                        }
                        Some(recipient) => format!("Написать процессу «{}»...", recipient.name),
                        None if entity == NodeEntityKind::Human => {
                            "Написать человеку...".to_owned()
                        }
                        None => target.composer_hint(),
                    };
                    let input = message_field(ui, &mut state.composer, input_id, &hint);
                    if input.changed() {
                        state.mention_index = 0;
                    }
                    send |= input.has_focus()
                        && ui
                            .input(|event| event.key_pressed(Key::Enter) && !event.modifiers.shift);
                    let actions = render_footer(ui, state, target, voice_data, reply);
                    send |= actions.send;
                    (input, actions)
                });
            if composer.inner.0.has_focus() {
                ui.painter().rect_stroke(
                    composer.response.rect,
                    CornerRadius::same(8),
                    Stroke::new(1.0, style::BORDER_FOCUS),
                    StrokeKind::Inside,
                );
            }
            show_mention_menu(
                ui,
                state,
                input_id,
                recipients,
                composer.response.rect,
                key_moved,
            );
            (send, composer.inner.1)
        });
    ui.painter().line_segment(
        [
            wrap.response.rect.left_top(),
            wrap.response.rect.right_top(),
        ],
        Stroke::new(1.0, style::SECTION_BORDER),
    );
    let mut action = wrap.inner.1;
    action.send = wrap.inner.0;
    action.close_dictation_notice = close_dictation_notice;
    action.widget_actions = Vec::new();
    action
}

/// Кнопки под текстом: слева вложения, справа звонок, диктовка и отправка.
fn render_footer(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
    voice_data: &VoicePanelData,
    reply: Option<&str>,
) -> ComposerAction {
    let mut action = ComposerAction::default();
    let size = Vec2::new(ui.available_width(), controls::HEIGHT);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        action.attach_files = super::attach::plus(ui, state, &target.id);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            action.send = controls::main_icon(ui, Lucide::SendHorizontal, "Отправить").clicked();
            action.dictate = dictation_button(ui, voice_data);
            match reply {
                Some(reply) => {
                    action.human_reply = controls::icon(ui, Lucide::User, reply).clicked()
                }
                None => action.talk = talk_button(ui, voice_data),
            }
        });
    });
    action
}

/// «Звонок». Идущий звонок можно завершить всегда.
fn talk_button(ui: &mut Ui, voice_data: &VoicePanelData) -> bool {
    let error = voice_data.button_status == "Ошибка";
    let status = (voice_data.in_call || error).then_some(voice_data.button_status.as_str());
    let hint = match (voice_data.in_call, error) {
        (true, _) => "Завершить звонок",
        (_, true) => "Звонок не получился. Позвонить ещё раз",
        _ => "Звонок",
    };
    let enabled = voice_data.in_call || !voice_data.calls_off;
    let button = ui
        .add_enabled_ui(enabled, |ui| {
            controls::live(ui, Lucide::Phone, hint, status)
        })
        .inner;
    button
        .on_disabled_hover_text("Звонки выключены в настройках")
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictated_text_continues_what_is_already_typed() {
        let context = egui::Context::default();
        let mut state = SidebarState::default();
        state.composer = "Проверь".to_owned();
        insert_dictated(&context, &mut state, "sales", "остатки.");
        insert_dictated(&context, &mut state, "sales", "И цены.");
        assert_eq!(state.composer, "Проверь остатки. И цены.");
    }

    #[test]
    fn composer_buttons_stand_at_both_edges_at_any_width() {
        for (width, in_call) in [(280.0, false), (280.0, true), (640.0, true)] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            let target = SidebarTarget::poly();
            let voice_data = VoicePanelData {
                in_call,
                dictation_busy: in_call,
                button_status: "Слушает".to_owned(),
                ..Default::default()
            };
            let (mut row, mut area) = (Rect::NOTHING, Rect::NOTHING);
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(width, 600.0), |ui| {
                        area = ui.max_rect();
                        row = ui
                            .scope(|ui| render_footer(ui, &mut state, &target, &voice_data, None))
                            .response
                            .rect;
                    });
                });
            });
            output.textures_delta.clear();
            assert_eq!(row.height(), controls::HEIGHT);
            assert!(
                row.left() >= area.left() - 0.1 && row.right() <= area.right() + 0.1,
                "{width}: {row:?} / {area:?}"
            );
        }
    }

    #[test]
    fn composer_input_stays_inside_sidebar_at_multiple_widths() {
        let mut previous_input_width = 0.0;
        for width in [280.0, 400.0, 640.0] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            let target = SidebarTarget::poly();
            let voice_data = crate::app::voice::VoicePanelData {
                working: false,
                status_title: String::new(),
                button_status: "Начать разговор".to_owned(),
                ..Default::default()
            };
            let mut clip = Rect::NOTHING;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(width, 600.0), |ui| {
                        clip = ui.clip_rect();
                        let _ = render_composer(ui, &mut state, &target, &[], &voice_data);
                    });
                });
            });
            output.textures_delta.clear();
            let input = context
                .read_response(egui::Id::new((
                    "workspace_composer_input",
                    target.id.as_str(),
                )))
                .expect("composer input response");
            assert!(
                input.rect.left() >= clip.left() - 0.1,
                "input escaped left at {width}: {:?} / {clip:?}",
                input.rect
            );
            assert!(
                input.rect.right() <= clip.right() + 0.1,
                "input escaped right at {width}: {:?} / {clip:?}",
                input.rect
            );
            assert!(
                input.rect.width() > previous_input_width,
                "input did not grow with sidebar width {width}: {:?}",
                input.rect
            );
            previous_input_width = input.rect.width();
        }
    }
}

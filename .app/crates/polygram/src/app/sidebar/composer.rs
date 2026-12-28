//! Поле ввода выбранного чата: текст, файлы, получатель через «@» и кнопки.

use egui::{
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
    Align, Context, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout, Margin, Modifiers,
    Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2,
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

/// Высота с одной строкой кнопок, без строк получателя и вложений.
const BASE_HEIGHT: f32 = 132.0;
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
    pub pause: bool,
    pub description_save: Option<(String, String)>,
    pub widget_actions: Vec<ChatAction>,
    /// Переход в исходную сессию другого чата.
    pub open_session: Option<super::sessions::SessionLink>,
    /// Кнопка в расходе сессии.
    pub usage: Option<super::usage_panel::Press>,
}

/// Возвращает высоту composer с полными кнопками, перенесёнными по строкам,
/// и со строками получателя и вложений, когда они есть.
pub fn composer_height(
    ui: &mut Ui,
    state: &SidebarState,
    voice_data: &VoicePanelData,
    reply: Option<&str>,
) -> f32 {
    let available = (ui.available_width() - 48.0).max(0.0);
    let [pause, talk, send] = footer_widths(ui, voice_data, reply);
    let rows = footer_row_count(available, pause, talk, send);
    let extra = usize::from(state.outgoing_target.is_some())
        + usize::from(!state.pending_attachments.is_empty())
        + usize::from(!voice_data.dictation_notice.is_empty());
    BASE_HEIGHT + rows.saturating_sub(1) as f32 * 36.0 + extra as f32 * (EXTRA_ROW + 8.0)
}

fn footer_widths(ui: &mut Ui, voice_data: &VoicePanelData, reply: Option<&str>) -> [f32; 3] {
    let talk_label = if let Some(label) = reply {
        label
    } else {
        &voice_data.button_status
    };
    [
        text_width(ui, "Пауза", style::medium(12.0)) + 37.0,
        text_width(ui, talk_label, style::medium(12.0)) + 37.0,
        text_width(ui, "Отправить", style::medium(12.0)) + 37.0,
    ]
}

fn footer_row_count(width: f32, pause: f32, talk: f32, send: f32) -> usize {
    const GAP: f32 = 8.0;
    const OUTER: f32 = 4.0;
    let available = (width - OUTER).max(0.0);
    let mut rows = 1;
    let mut line_width = 0.0;
    for button_width in [pause, talk, send] {
        let needed = if line_width > 0.0 {
            line_width + GAP + button_width
        } else {
            button_width
        };
        if line_width > 0.0 && needed > available {
            rows += 1;
            line_width = button_width;
        } else {
            line_width = needed;
        }
    }
    rows
}

fn footer_height_for(ui: &mut Ui, voice_data: &VoicePanelData, reply: Option<&str>) -> f32 {
    let [pause, talk, send] = footer_widths(ui, voice_data, reply);
    let rows = footer_row_count(ui.available_width(), pause, talk, send);
    rows as f32 * 28.0 + rows.saturating_sub(1) as f32 * 8.0
}

/// Поле ввода выбранного чата.
pub fn input_id(target_id: &str) -> Id {
    Id::new(("workspace_composer_input", target_id))
}

/// «Диктовать» начинает запись, «Готово» превращает её в текст.
pub(super) fn dictation_button(ui: &mut Ui, voice_data: &VoicePanelData) -> bool {
    let (label, enabled) = match voice_data.dictation {
        DictationStep::Starting => ("Включаю…", false),
        DictationStep::Listening => ("Готово", true),
        DictationStep::Writing => ("Пишу…", false),
        _ => ("Диктовать", !voice_data.dictation_busy),
    };
    ui.add_enabled_ui(enabled, |ui| controls::button(ui, Some(Lucide::Mic), label))
        .inner
        .on_hover_text("Сказать сообщение голосом: слова появятся в поле, отправишь сам")
        .on_disabled_hover_text("Идёт звонок, микрофон занят. Завершите звонок, чтобы диктовать")
        .clicked()
}

/// Показывает слова диктовки прямо в поле, пока человек говорит. Каждый раз заменяет прежние.
pub fn show_dictated(ctx: &Context, state: &mut SidebarState, target_id: &str, words: &str) {
    if words.is_empty() || state.dictating.as_ref().is_some_and(|(target, shown)| target == target_id && shown == words) {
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
    // Связь или узел могли исчезнуть, пока сообщение набирали.
    let outgoing = state
        .outgoing_target
        .take()
        .and_then(|id| recipients.iter().find(|recipient| recipient.id == id));
    state.outgoing_target = outgoing.map(|recipient| recipient.id.clone());
    let input_id = input_id(&target.id);
    let key_moved = handle_mention_keys(ui, state, input_id, recipients);
    let mut attach_files = false;
    let mut dictate = false;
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
                .corner_radius(CornerRadius::same(6))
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
                        close_dictation_notice = extra_row(ui, &voice_data.dictation_notice, "Закрыть");
                    }
                    let hint = match outgoing {
                        _ if voice_data.dictation == DictationStep::Listening => "Говорите…".to_owned(),
                        Some(recipient) if recipient.kind == SidebarTargetKind::Department => {
                            format!("Написать отделу «{}»...", recipient.name)
                        }
                        Some(recipient) => format!("Написать процессу «{}»...", recipient.name),
                        None if entity == NodeEntityKind::Human => {
                            "Написать человеку...".to_owned()
                        }
                        None => target.composer_hint(),
                    };
                    let input = ui
                        .allocate_ui_with_layout(
                            Vec2::new(ui.available_width(), 44.0),
                            Layout::right_to_left(Align::Min),
                            |ui| {
                                // Поли на Gemini файлов не открывает, а текст заметки получает вместе с сообщением.
                                let files = target.kind != SidebarTargetKind::Poly || state.node_config(&target.id).claude.enabled;
                                attach_files = super::attach::plus(ui, state, files);
                                dictate = dictation_button(ui, voice_data);
                                ui.add_sized(
                                    Vec2::new(ui.available_width(), 44.0),
                                    TextEdit::multiline(&mut state.composer)
                                        .return_key(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, Key::Enter))
                                        .id(input_id)
                                        .frame(Frame::NONE)
                                        .font(style::regular(12.5))
                                        .text_color(style::TEXT)
                                        .desired_width(ui.available_width())
                                        .hint_text(
                                            RichText::new(hint)
                                                .font(style::regular(12.5))
                                                .color(style::TEXT_DIM),
                                        ),
                                )
                            },
                        )
                        .inner;
                    if input.changed() {
                        state.mention_index = 0;
                    }
                    send |= input.has_focus()
                        && ui
                            .input(|event| event.key_pressed(Key::Enter) && !event.modifiers.shift);
                    let footer_height = footer_height_for(ui, voice_data, reply);
                    let (footer, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), footer_height),
                        Sense::hover(),
                    );
                    let actions = render_footer(ui, footer, voice_data, reply);
                    send |= actions.send;
                    (input, actions)
                });
            if composer.inner.0.has_focus() {
                ui.painter().rect_stroke(
                    composer.response.rect,
                    CornerRadius::same(6),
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
    action.attach_files = attach_files;
    action.dictate = dictate;
    action.close_dictation_notice = close_dictation_notice;
    action.widget_actions = Vec::new();
    action
}

fn render_footer(
    ui: &mut Ui,
    rect: Rect,
    voice_data: &VoicePanelData,
    reply: Option<&str>,
) -> ComposerAction {
    let human = reply.is_some();
    let talk_label = if let Some(label) = reply {
        label.to_owned()
    } else {
        voice_data.button_status.clone()
    };
    let [pause_width, talk_width, send_width] = footer_widths(ui, voice_data, reply);
    let rows = footer_row_count(rect.width(), pause_width, talk_width, send_width);
    if rows > 1 {
        let mut action = ComposerAction::default();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            for (id, label, icon, width) in [
                ("pause", "Пауза", "pause", pause_width),
                (
                    "talk",
                    talk_label.as_str(),
                    if human { "user" } else { "mic" },
                    talk_width,
                ),
                ("send", "Отправить", "send-horizontal", send_width),
            ] {
                let (button_rect, _) =
                    ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
                let response = if id == "talk" {
                    talk_button(ui, button_rect, label, human, voice_data)
                } else {
                    secondary_button(ui, button_rect, id, label, icon)
                };
                match id {
                    "pause" => {
                        action.pause |= response.clicked();
                    }
                    "talk" => {
                        if human {
                            action.human_reply |= response.clicked();
                        } else {
                            action.talk |= response.clicked();
                        }
                    }
                    "send" => action.send |= response.clicked(),
                    _ => {}
                }
            }
        });
        return action;
    }
    let [pause_rect, talk_rect, send_rect] =
        footer_button_rects(rect, pause_width, talk_width, send_width);

    let pause = secondary_button(ui, pause_rect, "pause", "Пауза", "pause")
        .on_hover_text("Пауза или продолжение");
    let talk = talk_button(ui, talk_rect, &talk_label, human, voice_data);
    let send = secondary_button(ui, send_rect, "send", "Отправить", "send-horizontal");
    ComposerAction {
        send: send.clicked(),
        human_reply: human && talk.clicked(),
        talk: !human && talk.clicked(),
        pause: pause.clicked(),
        ..ComposerAction::default()
    }
}

/// Сохраняет промежутки 8 px, сжимая сами кнопки при недостатке ширины.
fn footer_button_rects(rect: Rect, pause: f32, talk: f32, send: f32) -> [Rect; 3] {
    const GAP: f32 = 8.0;
    const OUTER: f32 = 4.0;
    let total = pause + talk + send;
    let available = (rect.width() - OUTER - GAP * 2.0).max(0.0);
    let pause_width = pause.max(28.0);
    let talk_width = talk.max(28.0);
    let send_width = send.max(28.0);
    let used = pause_width + talk_width + send_width + GAP * 2.0;
    let mut x = if total <= available {
        rect.right() - used
    } else {
        rect.left() + OUTER
    };
    let pause_rect = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(pause_width, 28.0));
    x = pause_rect.right() + GAP;
    let talk_rect = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(talk_width, 28.0));
    x = talk_rect.right() + GAP;
    let send_rect = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(send_width, 28.0));
    [pause_rect, talk_rect, send_rect]
}

/// «Звонок» или ручной ответ. Идущий звонок можно завершить всегда.
fn talk_button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    human: bool,
    voice_data: &VoicePanelData,
) -> Response {
    if human {
        return secondary_button(ui, rect, "talk", label, "user");
    }
    let enabled = voice_data.in_call || !voice_data.calls_off;
    let response = button(ui, rect, "talk", label, "phone", enabled);
    if voice_data.in_call {
        response.on_hover_text("Завершить звонок")
    } else if voice_data.calls_off {
        response.on_hover_text("Звонки выключены в настройках")
    } else {
        response
    }
}

fn secondary_button(ui: &mut Ui, rect: Rect, id: &str, label: &str, icon: &str) -> Response {
    button(ui, rect, id, label, icon, true)
}

fn button(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    label: &str,
    icon: &str,
    enabled: bool,
) -> Response {
    let response = ui.interact(
        rect,
        egui::Id::new(("workspace_composer_button", id)),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let hovered = enabled && response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let content_color = if hovered {
        style::TEXT
    } else if !enabled {
        style::TEXT_DIM
    } else {
        style::TEXT_SECONDARY
    };
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(4),
        if hovered {
            style::PAUSE_HOVER_BG
        } else {
            style::PAUSE_BG
        },
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(
            1.0,
            if hovered {
                style::BORDER_HOVER
            } else {
                style::BORDER
            },
        ),
        StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        Vec2::splat(12.0),
    );
    if icon == "pause" {
        for x in [icon_rect.left() + 2.0, icon_rect.right() - 4.0] {
            ui.painter().rect_filled(
                Rect::from_min_size(egui::pos2(x, icon_rect.top() + 1.0), Vec2::new(2.5, 10.0)),
                CornerRadius::same(1),
                content_color,
            );
        }
    } else {
        style::paint_icon(ui, icon_rect, icon, content_color);
    }
    text::paint_single_line(
        ui,
        Rect::from_min_max(
            egui::pos2(icon_rect.right() + 5.0, rect.top()),
            rect.max - Vec2::new(10.0, 0.0),
        ),
        label,
        style::medium(12.0),
        content_color,
    );
    response
}

fn text_width(ui: &mut Ui, value: &str, font: FontId) -> f32 {
    ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(value.to_owned(), font, style::TEXT)
            .size()
            .x
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_footer_wraps_whole_buttons_without_shrinking() {
        let rows = footer_row_count(200.0, 90.0, 100.0, 95.0);
        assert_eq!(rows, 3);
        assert_eq!(footer_row_count(500.0, 70.0, 90.0, 90.0), 1);
    }

    #[test]
    fn wide_footer_keeps_buttons_right_aligned() {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(500.0, 28.0));
        let [pause, talk, send] = footer_button_rects(rect, 70.0, 90.0, 90.0);
        assert_eq!(send.right(), rect.right());
        assert_eq!(talk.left() - pause.right(), 8.0);
        assert_eq!(send.left() - talk.right(), 8.0);
    }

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
    fn composer_buttons_keep_full_size_at_multiple_widths() {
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
            for id in ["pause", "talk", "send"] {
                let response = context
                    .read_response(egui::Id::new(("workspace_composer_button", id)))
                    .unwrap_or_else(|| panic!("missing {id} at width {width}"));
                assert!(
                    response.rect.width() >= 60.0,
                    "{id} too narrow at {width}: {:?}",
                    response.rect
                );
                assert_eq!(response.rect.height(), 28.0);
                assert!(
                    response.rect.right() <= clip.right() + 0.1,
                    "{id} escaped right at {width}: {:?} / {clip:?}",
                    response.rect
                );
                assert!(
                    response.rect.bottom() <= clip.bottom() + 0.1,
                    "{id} escaped bottom at {width}: {:?} / {clip:?}",
                    response.rect
                );
            }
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

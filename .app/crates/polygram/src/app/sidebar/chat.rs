//! Сообщения выбранного чата: переписка, вложения и действия по наведению.

use egui::{
    Align, CornerRadius, FontId, Frame, Label, Layout, Margin, Rect, RichText, Sense, Stroke, Ui,
    Vec2,
};
use egui_lucide::Lucide;

use crate::app::{controls, guide};
use super::{
    composer, markdown, result_card,
    model::{SidebarTarget, SidebarTargetKind, AGENT_ROOT_ID},
    note_send::{PLAN, PLAN_YES},
    state::{ChatAction, ChatActionKind, ChatWidget, Grant, MessageRole, SidebarMessage, SidebarState},
    style, text,
};

/// Место под время и действия есть всегда, чтобы переписка не прыгала при наведении.
const META_HEIGHT: f32 = 22.0;

pub fn render_messages(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    recipients: &[SidebarTarget],
    is_process: bool,
    has_result: bool,
) -> Vec<ChatAction> {
    let mut actions = Vec::new();
    let shown = state
        .shown_session(target_id)
        .map(|session| session.id.clone());
    // Номер остаётся номером в полной ленте: по нему работает «Передать».
    let mut messages: Vec<(usize, SidebarMessage)> = state
        .chats
        .get(target_id)
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, message)| message.session_id == shown)
        .map(|(index, message)| (index, message.clone()))
        .collect();
    let last = messages.last().map(|(index, _)| *index);
    for (message_index, message) in &mut messages {
        // Готовые ответы Поли относятся только к её последним словам.
        if Some(*message_index) != last {
            message.widgets.retain(|widget| !is_guide_reply(widget));
        }
        render_message(
            ui,
            state,
            target_id,
            recipients,
            is_process,
            has_result,
            message,
            *message_index,
            &mut actions,
        );
    }
    let plan = messages.last().filter(|(_, message)| target_id == AGENT_ROOT_ID && message.role == MessageRole::Agent && message.text.trim_end().ends_with(PLAN));
    if let Some(event) = plan.and_then(|(_, message)| message.event_id.as_ref()).filter(|event| !state.declined_plans.contains(*event)) {
        ui.horizontal(|ui| {
            if controls::main_button(ui, "Добавить на карту", true) {
                let kind = ChatActionKind::Reply { target_id: target_id.to_owned(), text: PLAN_YES.to_owned() };
                actions.push(ChatAction { id: format!("plan:{event}"), label: "Добавить на карту".to_owned(), kind });
            }
            if controls::plain_button(ui, "Не сейчас") {
                state.declined_plans.insert(event.clone());
            }
        });
        ui.add_space(10.0);
    }
    actions
}

fn wrap_text_to_width(ui: &mut Ui, text: &str, font: FontId, max_width: f32) -> String {
    if text.is_empty() || max_width <= 0.0 {
        return text.to_owned();
    }
    ui.fonts_mut(|fonts| {
        let mut output = String::new();
        let mut line = String::new();
        for character in text.chars() {
            if character == '\n' {
                output.push_str(&line);
                output.push('\n');
                line.clear();
                continue;
            }
            let mut candidate = line.clone();
            candidate.push(character);
            let width = fonts
                .layout_no_wrap(candidate, font.clone(), style::TEXT)
                .size()
                .x;
            if width > max_width && !line.is_empty() {
                output.push_str(&line);
                output.push('\n');
                line.clear();
            }
            line.push(character);
        }
        output.push_str(&line);
        output
    })
}

pub(super) fn bubble(user: bool) -> Frame {
    let (fill, border) = if user {
        (style::HOVER_BG, style::BORDER)
    } else {
        (style::AGENT_BUBBLE_BG, style::CHIP_BORDER)
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(11, 8))
}

/// Ответ, который агент ещё пишет. В переписку он попадёт целиком.
pub fn render_partial(ui: &mut Ui, text: &str) {
    ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
        ui.set_max_width(ui.available_width() * 0.86);
        bubble(false).show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                // Ссылки нажимаются, когда ответ дописан.
                let _ = markdown::render(ui, text, style::AGENT_TEXT, markdown::TEXT_SIZE, &mut |_, _| false);
            });
        });
    });
}

fn render_message(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    recipients: &[SidebarTarget],
    is_process: bool,
    has_result: bool,
    message: &SidebarMessage,
    message_index: usize,
    actions: &mut Vec<ChatAction>,
) -> Rect {
    let user = message.role == MessageRole::User;
    let mut bubble_rect = Rect::NOTHING;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let layout = if user {
            Layout::right_to_left(Align::Min)
        } else {
            Layout::left_to_right(Align::Min)
        };
        ui.with_layout(layout, |ui| {
            // Карточка результата занимает всю ширину, обычная реплика её часть.
            let card = message.result.as_deref();
            ui.set_max_width(ui.available_width() * if card.is_some() { 1.0 } else { 0.86 });
            let response = bubble(user).show(ui, |ui| {
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        if let Some(card) = card {
                            ui.set_width(ui.available_width());
                            result_card::render_head(ui, card);
                        }
                        if let Some(source_name) = message.source_name.as_deref() {
                            ui.label(
                                RichText::new(source_name)
                                    .font(style::medium(10.5))
                                    .color(style::TEXT_DIM),
                            );
                        }
                        if !message.text.is_empty() {
                            let color = if user { style::TEXT } else { style::AGENT_TEXT };
                            let folder = state.node_config(target_id).claude.folder;
                            let mut image = |ui: &mut Ui, path: &str| {
                                let path = std::path::Path::new(&folder).join(path);
                                // Сетевой адрес не открывается сам: он выдал бы вход Windows чужому серверу.
                                let shown = !crate::app::open_path::is_network(&path) && path.is_absolute();
                                super::notes_view::draw_image(ui, state, Some(path.as_path()).filter(|_| shown))
                            };
                            if let Some(link) = markdown::render(ui, &message.text, color, markdown::TEXT_SIZE, &mut image) {
                                state.follow = Some(link);
                            }
                        }
                        for (widget_index, widget) in message.widgets.iter().enumerate() {
                            if card.is_some() && result_card::repeats_card(widget) {
                                continue;
                            }
                            let instance_id = widget_instance_id(
                                target_id,
                                message.event_id.as_deref(),
                                message_index,
                                widget_index,
                            );
                            render_widget(ui, state, target_id, &instance_id, widget, actions);
                        }
                        if let Some(card) = card {
                            result_card::render_foot(ui, target_id, message_index, card, actions);
                        }
                    });
                });
            bubble_rect = response.response.rect;
        });
        let (meta, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), META_HEIGHT), Sense::hover());
        let area = Rect::from_min_max(egui::pos2(meta.left(), bubble_rect.top()), meta.max);
        if ui.rect_contains_pointer(area) {
            render_meta(
                ui,
                state,
                target_id,
                recipients,
                is_process,
                has_result,
                message,
                message_index,
                meta,
                actions,
            );
        }
    });
    bubble_rect
}

/// Время и действия сообщения; видны, только пока на него наведён курсор.
fn render_meta(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    recipients: &[SidebarTarget],
    is_process: bool,
    has_result: bool,
    message: &SidebarMessage,
    message_index: usize,
    rect: Rect,
    actions: &mut Vec<ChatAction>,
) {
    let user = message.role == MessageRole::User;
    // Ответить узлу-отправителю можно, только если иерархия и связи это разрешают.
    let sender = message
        .source_id
        .as_deref()
        .and_then(|id| recipients.iter().find(|recipient| recipient.id == id));
    let layout = if user {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    // Справа налево порядок обратный, чтобы время всегда стояло первым.
    let order = if user { [5, 4, 3, 2, 1, 0] } else { [0, 1, 2, 3, 4, 5] };
    let branch_from = super::branch::step(state, target_id, message);
    for item in order {
        match (item, sender) {
            // Старые сообщения хранят вместо времени слово «сейчас».
            (0, _) if message.time != "сейчас" => {
                ui.label(
                    RichText::new(short_time(&message.time))
                        .font(style::mono(10.0))
                        .color(style::TEXT_DIM),
                )
                .on_hover_text(&message.time);
            }
            (1, _) => {
                if meta_icon(&mut ui, Lucide::Forward, "Передать").clicked() {
                    actions.push(ChatAction {
                        id: format!("forward:{target_id}:{message_index}"),
                        label: "Передать".to_owned(),
                        kind: ChatActionKind::ForwardMessage {
                            source_id: target_id.to_owned(),
                            message_index,
                        },
                    });
                }
            }
            (2, _) if is_process && has_result => {
                let label = "Отметить как результат";
                if meta_icon(&mut ui, Lucide::Check, label).clicked() {
                    actions.push(ChatAction {
                        id: format!("result:{target_id}:{message_index}"),
                        label: label.to_owned(),
                        kind: ChatActionKind::MarkResult {
                            process_id: target_id.to_owned(),
                            message_index,
                        },
                    });
                }
            }
            (3, _) if !message.text.is_empty() => {
                if meta_icon(&mut ui, Lucide::Copy, "Скопировать сообщение").clicked() {
                    ui.ctx().copy_text(message.text.clone());
                }
            }
            (5, _) => {
                let Some(event_id) = branch_from else {
                    continue;
                };
                let label = "Повторить в новой ветке";
                if meta_icon(&mut ui, Lucide::RotateCcw, label).clicked() {
                    actions.push(ChatAction {
                        id: format!("branch:{target_id}:{event_id}"),
                        label: label.to_owned(),
                        kind: ChatActionKind::RepeatInBranch {
                            target_id: target_id.to_owned(),
                            event_id: event_id.to_owned(),
                        },
                    });
                }
            }
            (4, Some(sender)) => {
                let label = if sender.kind == SidebarTargetKind::Department {
                    "Написать отделу"
                } else {
                    "Написать процессу"
                };
                if meta_icon(&mut ui, Lucide::Reply, label).clicked() {
                    state.outgoing_target = Some(sender.id.clone());
                    let input = composer::input_id(target_id);
                    ui.memory_mut(|memory| memory.request_focus(input));
                }
            }
            _ => {}
        }
    }
}

/// Действие сообщения одной иконкой; название видно при наведении.
pub(super) fn meta_icon(ui: &mut Ui, icon: Lucide, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(META_HEIGHT), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), style::HOVER_BG);
    }
    let color = if response.hovered() { style::TEXT } else { style::TEXT_DIM };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(14.0));
    crate::app::icons::paint_lucide_image(ui, icon_rect, icon, color);
    response.on_hover_text(label)
}

/// «22.12.2026 18:20» → «18:20»; полная дата видна при наведении на время.
pub(super) fn short_time(time: &str) -> &str {
    time.split_once(' ').map_or(time, |(_, clock)| clock)
}

fn widget_instance_id(
    target_id: &str,
    event_id: Option<&str>,
    message_index: usize,
    widget_index: usize,
) -> String {
    format!(
        "chat-widget:{target_id}:{}:{message_index}:{widget_index}",
        event_id.unwrap_or("no-event")
    )
}

pub(super) fn render_widget(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    instance_id: &str,
    widget: &ChatWidget,
    actions: &mut Vec<ChatAction>,
) {
    ui.push_id(instance_id, |ui| {
        render_widget_content(ui, state, target_id, instance_id, widget, actions);
    });
}

fn render_widget_content(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    instance_id: &str,
    widget: &ChatWidget,
    actions: &mut Vec<ChatAction>,
) {
    match widget {
        ChatWidget::Status { text } => {
            ui.add_space(4.0);
            let wrapped = wrap_text_to_width(ui, text, style::medium(11.5), ui.available_width());
            ui.label(
                RichText::new(wrapped)
                    .font(style::medium(11.5))
                    .color(style::TEXT_DIM),
            );
        }
        ChatWidget::Image { title, path, alt } => {
            ui.add_space(6.0);
            if !title.is_empty() {
                ui.label(
                    RichText::new(title)
                        .font(style::medium(11.5))
                        .color(style::TEXT),
                );
            }
            let response = render_cached_image(ui, state, path, instance_id, alt, 280.0);
            if response.clicked() {
                actions.push(ChatAction {
                    id: format!("open:{path}"),
                    label: "Открыть".to_owned(),
                    kind: ChatActionKind::OpenPath { path: path.clone() },
                });
            }
        }
        ChatWidget::Comparison {
            title,
            before_path,
            after_path,
        } => {
            ui.add_space(6.0);
            ui.label(
                RichText::new(title)
                    .font(style::medium(11.5))
                    .color(style::TEXT),
            );
            for (label, path) in [("До", before_path), ("После", after_path)] {
                ui.label(
                    RichText::new(label)
                        .font(style::regular(10.5))
                        .color(style::TEXT_DIM),
                );
                let response = render_cached_image(
                    ui,
                    state,
                    path,
                    &format!("{instance_id}:{label}"),
                    label,
                    190.0,
                );
                if response.clicked() {
                    actions.push(ChatAction {
                        id: format!("open:{path}"),
                        label: "Открыть".to_owned(),
                        kind: ChatActionKind::OpenPath { path: path.clone() },
                    });
                }
            }
        }
        ChatWidget::File {
            title,
            path,
            open_label,
        } => {
            render_file(ui, title, path, open_label, actions);
        }
        ChatWidget::Note { id, title, text, quote } => {
            ui.add_space(6.0);
            let label = if *quote { format!("Цитата из заметки «{title}»") } else { format!("Заметка «{title}»") };
            if chat_action_button(ui, &label).clicked() {
                actions.push(ChatAction { id: format!("note:{id}"), label, kind: ChatActionKind::OpenNote { note_id: id.clone() } });
            }
            if *quote {
                ui.add(egui::Label::new(RichText::new(text).font(style::regular(12.0)).color(style::TEXT_MUTED)).wrap());
            }
        }
        ChatWidget::Secret {
            title,
            provider,
            configured,
        } => {
            ui.add_space(6.0);
            ui.label(
                RichText::new(title)
                    .font(style::medium(11.5))
                    .color(style::TEXT),
            );
            let input_id = format!("secret:{target_id}:{provider}");
            let input = state.secret_inputs.entry(input_id.clone()).or_default();
            ui.add(
                egui::TextEdit::singleline(input)
                    .margin(controls::FIELD)
                    .password(true)
                    .hint_text(if *configured {
                        "••••••••••••"
                    } else {
                        "Введите новый секрет"
                    })
                    .desired_width(ui.available_width()),
            );
            let label = if *configured {
                "Заменить ключ"
            } else {
                "Сохранить ключ"
            };
            if chat_action_button(ui, label).clicked() {
                actions.push(ChatAction {
                    id: input_id,
                    label: label.to_owned(),
                    kind: ChatActionKind::SaveSecret {
                        target_id: target_id.to_owned(),
                        provider: provider.clone(),
                    },
                });
            }
        }
        ChatWidget::Change(change) => guide::chips::render_change(ui, change, state.stale_changes.contains(&change.id), actions),
        ChatWidget::Actions {
            actions: widget_actions,
        } => {
            ui.add_space(7.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                // Разрешения шире одного шага спрятаны в список у «Разрешить».
                let wider = |action: &&ChatAction| {
                    matches!(&action.kind, ChatActionKind::AnswerStep { allow: true, grant, .. } if *grant != Grant::Once)
                };
                let more: Vec<_> = widget_actions.iter().filter(wider).collect();
                for action in widget_actions.iter().filter(|action| !wider(action)) {
                    if chat_action_button(ui, &action.label).clicked() {
                        actions.push(action.clone());
                    }
                    if !more.is_empty() && matches!(action.kind, ChatActionKind::AnswerStep { allow: true, .. }) {
                        controls::menu(ui, None, RichText::new("Ещё").font(style::medium(12.0)), false, |ui| {
                            ui.set_width(300.0);
                            for action in &more {
                                if controls::menu_item(ui, None, &action.label, false) {
                                    actions.push((*action).clone());
                                }
                            }
                        });
                    }
                }
            });
        }
    }
}

fn is_guide_reply(widget: &ChatWidget) -> bool {
    matches!(widget, ChatWidget::Actions { actions } if actions.iter().any(|action| matches!(action.kind, ChatActionKind::Guide(_))))
}

/// Файл одной строкой; полный путь виден при наведении на название.
fn render_file(
    ui: &mut Ui,
    title: &str,
    path: &str,
    open_label: &str,
    actions: &mut Vec<ChatAction>,
) {
    ui.add_space(6.0);
    let size = Vec2::new(ui.available_width(), 26.0);
    let row = ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        if controls::low_button(ui, open_label) {
            actions.push(ChatAction {
                id: format!("open:{path}"),
                label: open_label.to_owned(),
                kind: ChatActionKind::OpenPath {
                    path: path.to_owned(),
                },
            });
        }
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width().max(0.0), 26.0),
            Sense::hover(),
        );
        text::paint_single_line(ui, rect, title, style::medium(12.0), style::TEXT);
        response.on_hover_text(path);
    });
    let preview = text_preview(ui, path);
    if !preview.is_empty() {
        ui.add(Label::new(RichText::new(preview).font(style::regular(11.5)).color(style::TEXT_MUTED)).wrap());
    }
    ui.painter().line_segment(
        [row.response.rect.left_top(), row.response.rect.right_top()],
        Stroke::new(1.0, style::CHIP_BORDER),
    );
}

/// Начало текстового файла. Читается один раз, пока файл не изменился.
fn text_preview(ui: &Ui, path: &str) -> String {
    const SHOWN: usize = 160;
    let file = std::path::Path::new(path);
    let text = file.extension().is_some_and(|kind| ["txt", "md", "csv"].iter().any(|text| kind.eq_ignore_ascii_case(text)));
    let changed = text.then(|| std::fs::metadata(file).and_then(|data| data.modified()).ok()).flatten();
    let Some(changed) = changed else {
        return String::new();
    };
    let id = egui::Id::new(("file_preview", path, changed));
    if let Some(known) = ui.data(|data| data.get_temp::<String>(id)) {
        return known;
    }
    let mut start = Vec::new();
    if let Ok(file) = std::fs::File::open(file) {
        let _ = std::io::Read::read_to_end(&mut std::io::Read::take(file, 2048), &mut start);
    }
    let words = String::from_utf8_lossy(&start).split_whitespace().collect::<Vec<_>>().join(" ");
    let mut preview: String = words.trim_start_matches('\u{feff}').chars().take(SHOWN).collect();
    if words.chars().count() > SHOWN {
        preview.push('…');
    }
    ui.data_mut(|data| data.insert_temp(id, preview.clone()));
    preview
}

fn chat_action_button(ui: &mut Ui, label: &str) -> egui::Response {
    let text_width = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(label.to_owned(), style::medium(12.0), style::TEXT)
            .size()
            .x
    });
    let width = (text_width + 30.0)
        .clamp(96.0, 210.0)
        .min(ui.max_rect().width().max(0.0));
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(style::medium(12.0))
                .color(style::TEXT),
        )
        .min_size(Vec2::new(width, 34.0))
        .wrap_mode(egui::TextWrapMode::Wrap),
    )
}

fn render_cached_image(
    ui: &mut Ui,
    state: &mut SidebarState,
    path: &str,
    instance_id: &str,
    alt: &str,
    max_height: f32,
) -> egui::Response {
    match state.image_cache.load(ui.ctx(), path, instance_id) {
        Ok((texture, size)) => ui
            .add(
                egui::Image::new((texture.id(), size))
                    .max_width(ui.available_width())
                    .max_height(max_height)
                    .corner_radius(5.0),
            )
            .on_hover_text(alt),
        Err(error) => {
            let wrapped =
                wrap_text_to_width(ui, &error, style::regular(11.0), ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(wrapped)
                        .font(style::regular(11.0))
                        .color(style::LIVE_RED),
                )
                .wrap(),
            )
            .on_hover_text(path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_action_buttons_stay_horizontal_without_text_wrap() {
        let context = egui::Context::default();
        let mut rectangles = Vec::new();
        let mut output = context.run_ui(egui::RawInput::default(), |context| {
            egui::CentralPanel::default().show(context, |ui| {
                ui.horizontal(|ui| {
                    rectangles.push(chat_action_button(ui, "Провести экскурсию").rect);
                    rectangles.push(chat_action_button(ui, "Запустить").rect);
                });
            });
        });
        output.textures_delta.clear();
        assert_eq!(rectangles.len(), 2);
        assert!(rectangles[0].right() <= rectangles[1].left());
        assert_eq!(rectangles[0].height(), 34.0);
        assert!(rectangles.iter().all(|rect| rect.width() >= 96.0));
    }

    #[test]
    fn message_widgets_stack_below_text_and_stay_inside_sidebar() {
        let message = SidebarMessage {
            role: MessageRole::Agent,
            text: "Длинное сообщение Поли, которое должно перенестись на несколько строк в узком сайдбаре.".to_owned(),
            time: "сейчас".to_owned(),
            event_id: Some("layout-regression".to_owned()),
            source_id: None,
            source_name: None,
            hop: 0,
            session_id: None,
            claude: None,
            result: None,
            widgets: vec![ChatWidget::Actions {
                actions: vec![
                    ChatAction {
                        id: "tour".to_owned(),
                        label: "Провести экскурсию".to_owned(),
                        kind: ChatActionKind::TourEnterprise {
                            enterprise_id: "enterprise".to_owned(),
                        },
                    },
                    ChatAction {
                        id: "start".to_owned(),
                        label: "Запустить".to_owned(),
                        kind: ChatActionKind::StartEnterprise {
                            enterprise_id: "enterprise".to_owned(),
                        },
                    },
                ],
            }],
        };
        for width in [260.0, 400.0, 640.0] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            let mut actions = Vec::new();
            let mut bubble = Rect::NOTHING;
            let mut clip = Rect::NOTHING;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(width, 600.0), |ui| {
                        clip = ui.clip_rect();
                        bubble = render_message(
                            ui,
                            &mut state,
                            "agent-poly",
                            &[],
                            false, false,
                            &message,
                            0,
                            &mut actions,
                        );
                    });
                });
            });
            let mut message_position = None;
            let mut widget_positions = Vec::new();
            for clipped in &output.shapes {
                let egui::Shape::Text(text) = &clipped.shape else {
                    continue;
                };
                let content = text.galley.text();
                if content.contains("Длинное сообщение Поли") {
                    message_position = Some((text.pos.y, text.galley.size().y));
                } else if content.contains("Провести экскурсию") || content.contains("Запустить")
                {
                    let size = text.galley.size();
                    widget_positions.push((text.pos.y, text.pos.x + size.x));
                }
            }
            output.textures_delta.clear();
            assert!(
                bubble.left() >= clip.left() - 0.1,
                "bubble escaped left at {width}: {bubble:?} / {clip:?}"
            );
            assert!(
                bubble.right() <= clip.right() + 0.1,
                "bubble escaped right at {width}: {bubble:?} / {clip:?}"
            );
            let (message_top, message_height) =
                message_position.unwrap_or_else(|| panic!("message text at {width}"));
            assert_eq!(widget_positions.len(), 2, "widget positions at {width}");
            if width == 260.0 {
                assert!(
                    widget_positions[1].0 > widget_positions[0].0,
                    "action buttons did not wrap at narrow width: {widget_positions:?}"
                );
            }
            for (widget_top, widget_right) in widget_positions {
                assert!(
                    widget_top >= message_top + message_height - 0.1,
                    "widget is not below message at {width}: {widget_top} / {message_top} + {message_height}"
                );
                assert!(
                    widget_right <= clip.right() + 0.1,
                    "widget text escaped right at {width}: {widget_right} / {clip:?}"
                );
            }
        }
    }

    #[test]
    fn user_bubbles_stay_inside_sidebar_at_multiple_widths() {
        let message = SidebarMessage {
            role: MessageRole::User,
            text: "C:\\Users\\andre\\Desktop\\Фабрика кристаллов\\232\\916\\run-000018\\crystal.png — длинное сообщение пользователя".to_owned(),
            time: "сейчас".to_owned(),
            event_id: None,
            widgets: Vec::new(),
            source_id: None,
            source_name: None,
            hop: 0,
            session_id: None,
            claude: None,
            result: None,
        };
        for width in [260.0, 400.0, 640.0] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            let mut actions = Vec::new();
            let mut bubble = Rect::NOTHING;
            let mut clip = Rect::NOTHING;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(width, 600.0), |ui| {
                        clip = ui.clip_rect();
                        bubble = render_message(
                            ui,
                            &mut state,
                            "agent-poly",
                            &[],
                            false, false,
                            &message,
                            0,
                            &mut actions,
                        );
                    });
                });
            });
            output.textures_delta.clear();
            assert!(
                bubble.left() >= clip.left(),
                "bubble escaped left at {width}: {bubble:?} / {clip:?}"
            );
            assert!(
                bubble.right() <= clip.right() + 0.1,
                "bubble escaped right at {width}: {bubble:?} / {clip:?}"
            );
        }
    }

    #[test]
    fn check_marks_the_result_and_copy_takes_the_whole_message() {
        let mut message = SidebarMessage::new(MessageRole::Agent, "Отчёт\nготов".to_owned(), "s");
        message.event_id = Some("answer".to_owned());
        let context = egui::Context::default();
        let mut state = SidebarState::default();
        let mut frame = |events: Vec<egui::Event>| {
            let mut actions = Vec::new();
            let mut bubble = Rect::NOTHING;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut output = context.run_ui(input, |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    bubble = render_message(
                        ui, &mut state, "205", &[], true, true, &message, 0, &mut actions,
                    );
                });
            });
            output.textures_delta.clear();
            (bubble, actions, output.platform_output.commands)
        };
        let (bubble, _, _) = frame(Vec::new());
        let (mut marked, mut copied) = (0, Vec::new());
        for step in 0..36 {
            let pos = egui::pos2(bubble.left() + step as f32 * 11.0, bubble.bottom() + 11.0);
            frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let (_, actions, commands) = frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
                marked += actions
                    .iter()
                    .filter(|action| matches!(action.kind, ChatActionKind::MarkResult { .. }))
                    .count();
                copied.extend(commands.into_iter().filter_map(|command| match command {
                    egui::OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                }));
            }
        }
        assert!(marked > 0, "галочка не нажимается");
        assert!(!copied.is_empty(), "копирование не нажимается");
        assert!(copied.iter().all(|text| text == "Отчёт\nготов"));
    }

    #[test]
    fn long_path_wraps_without_losing_characters() {
        let context = egui::Context::default();
        let path =
            "C:\\Users\\andre\\Desktop\\Фабрика кристаллов\\232\\916\\run-000018\\crystal.png";
        let mut wrapped = String::new();
        let mut output = context.run_ui(egui::RawInput::default(), |context| {
            egui::CentralPanel::default().show(context, |ui| {
                wrapped = wrap_text_to_width(ui, path, style::mono(10.0), 80.0);
            });
        });
        output.textures_delta.clear();
        assert!(wrapped.contains('\n'));
        assert_eq!(wrapped.replace('\n', ""), path);
    }

    #[test]
    fn identical_widgets_get_unique_instance_ids() {
        let first = widget_instance_id("agent-poly", Some("event"), 0, 0);
        let second = widget_instance_id("agent-poly", Some("event"), 1, 0);
        assert_ne!(first, second);
        assert_ne!(first, widget_instance_id("agent-poly", Some("event"), 0, 1));
    }
}

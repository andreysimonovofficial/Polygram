//! Правая часть Sidebar для выбранной Поли, Отдела или Процесса.

use egui::{
    containers::Panel, CornerRadius, CursorIcon, Frame, Key, Label, Margin, Rect, Response,
    RichText, Sense, Stroke, TextEdit, Ui, Vec2,
};

use polygram_canvas::Theme;

use crate::app::guide;
use super::{
    chat, composer, evidence,
    model::{SidebarTarget, SidebarTargetKind},
    notes_view, session_panel,
    sessions::{SessionLink, SessionStatus},
    state::{ChatAction, ChatActionKind, NodeEntityKind, SidebarState, Tab},
    style, text, todo,
};
use crate::app::{
    node_agents::SupervisorChild,
    runs::{RunLine, RunState},
    voice,
};

/// Ширина колонки текста на полном экране.
pub(super) const COLUMN: f32 = 780.0;
/// Заметки шире: слева от текста стоит их список.
const NOTES: f32 = 1040.0;

/// Возвращает действия composer для диспетчеризации реального агента.
pub fn show(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
    voice_data: &voice::VoicePanelData,
    supervisor_children: &[SupervisorChild],
    recipients: &[SidebarTarget],
    target_text_active: bool,
    claude_activity: Option<&str>,
    partial_answer: Option<&str>,
    waits_for_server: bool,
    paused: bool,
    run_line: Option<&RunLine>,
    meter: &super::usage_panel::Meter,
) -> composer::ComposerAction {
    let agent_active = state.agent_is_active(&target.id)
        || target_text_active
        || (target.kind == SidebarTargetKind::Poly && voice_data.working);
    if !state.is_shown() {
        return composer::ComposerAction::default();
    }
    let current_evidence = state.current_evidence(&target.id).cloned();
    let mut action = composer::ComposerAction::default();
    let contents = |ui: &mut Ui, state: &mut SidebarState| {
            action.pause = render_header(ui, state, target, Some(paused));
            render_tabs(ui, state, target);
            if state.tab != Tab::Chat {
                action.open_session = render_page(ui, state, target);
                return;
            }
            action.description_save = render_description(ui, state, target);
            (action.open_session, action.usage) = session_panel::render_bar(ui, state, &target.id, paused, meter);
            render_waiting(ui, supervisor_children);
            let run_action = run_line.and_then(|line| render_run_line(ui, line, &target.id));
            let autopilot_off = render_autopilot(ui, state, &target.id);
            let shown = state
                .shown_session(&target.id)
                .map(|session| (session.id.clone(), session.status));
            let list_open = state.session_list_open;
            // Ход текущей работы не относится к открытой прошлой сессии.
            // У Поли запрос может идти в другой сессии, чем открытая.
            let other_poly_session = target.kind == SidebarTargetKind::Poly
                && target_text_active
                && !voice_data.working
                && shown
                    .as_ref()
                    .is_some_and(|(_, status)| *status != SessionStatus::Running);
            let agent_active = agent_active
                && !other_poly_session
                && (!state.viewed_sessions.contains_key(&target.id)
                    || shown
                        .as_ref()
                        .is_some_and(|(_, status)| *status == SessionStatus::Running));
            let working = agent_active
                || !paused
                    && shown
                        .as_ref()
                        .is_some_and(|(_, status)| *status == SessionStatus::Running);
            let entity = state.chat_entity(target);
            let mut measure = ui.new_child(egui::UiBuilder::new().max_rect(column_rect(ui, COLUMN)));
            let composer_height = composer::composer_height(&mut measure, state, voice_data, entity.reply_label());
            let poly = target.kind == SidebarTargetKind::Poly;
            let questions = if poly && !working && !list_open { std::mem::take(&mut state.guide_questions) } else { Vec::new() };
            let questions_height = guide::chips::height(&measure, &questions);
            let messages_height = (ui.available_height() - composer_height - questions_height).max(0.0);
            if poly {
                guide::mark(ui, "chat", ui.max_rect());
            }
            ui.allocate_ui(Vec2::new(ui.available_width(), messages_height), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt((
                        "workspace_process_chat_scroll",
                        &target.id,
                        list_open,
                        shown.as_ref().map(|(id, _)| id.as_str()),
                    ))
                    .auto_shrink([false, false])
                    .stick_to_bottom(!list_open)
                    .show(ui, |ui| column(ui, COLUMN, |ui| {
                        Frame::new()
                            .inner_margin(Margin {
                                left: 16,
                                top: 4,
                                right: 16,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                if list_open {
                                    session_panel::render_list(ui, state, &target.id, paused);
                                    return;
                                }
                                if poly && !questions.is_empty() && shown.is_none() {
                                    chat::render_partial(ui, guide::chips::HELLO);
                                }
                                action.widget_actions =
                                    chat::render_messages(
                                        ui,
                                        state,
                                        &target.id,
                                        recipients,
                                        target.kind == SidebarTargetKind::Process,
                                        target.has_result,
                                    );
                                if working {
                                    if let Some(evidence) = &current_evidence {
                                        evidence::render(ui, evidence);
                                    }
                                    if let Some(text) = partial_answer {
                                        chat::render_partial(ui, text);
                                    }
                                    if target.kind == SidebarTargetKind::Poly {
                                        render_live_line(ui, "Поли работает…")
                                            .on_hover_text(&voice_data.status_title);
                                    } else if let Some(activity) = claude_activity {
                                        render_live_line(ui, activity);
                                        if waits_for_server && crate::app::controls::low_button(ui, "Выполнить здесь") {
                                            action.widget_actions.push(ChatAction {
                                                id: format!("run-claude-here:{}", target.id),
                                                label: "Выполнить здесь".to_owned(),
                                                kind: ChatActionKind::RunClaudeHere {
                                                    target_id: target.id.clone(),
                                                },
                                            });
                                        }
                                        if crate::app::controls::low_button(ui, "Остановить") {
                                            action.widget_actions.push(ChatAction {
                                                id: format!("stop-claude:{}", target.id),
                                                label: "Остановить".to_owned(),
                                                kind: ChatActionKind::StopClaude {
                                                    target_id: target.id.clone(),
                                                },
                                            });
                                        }
                                    } else {
                                        render_live_line(ui, "Агент работает…");
                                    }
                                } else if entity.is_person()
                                    && shown.as_ref().is_some_and(|(_, status)| {
                                        *status == SessionStatus::AwaitingHuman
                                    })
                                {
                                    let waiting = if entity == NodeEntityKind::Me {
                                        "Ожидает ответа"
                                    } else {
                                        "Ожидает ответа человека"
                                    };
                                    render_live_line(ui, waiting);
                                }
                            });
                    }));
            });
            action.widget_actions.extend(autopilot_off.into_iter().chain(run_action));
            // Пустая строка вопросов сдвигала бы поле ввода за край окна.
            if !questions.is_empty() {
                action.widget_actions.extend(column(ui, COLUMN, |ui| guide::chips::show(ui, &questions)));
            }
            let composer_action = column(ui, COLUMN, |ui| composer::render_composer(ui, state, target, recipients, voice_data));
            // Остальное приходит целиком: новая кнопка поля ввода не потеряется по пути.
            action = composer::ComposerAction {
                pause: action.pause,
                description_save: action.description_save.take(),
                widget_actions: std::mem::take(&mut action.widget_actions),
                open_session: action.open_session.take(),
                usage: action.usage.take(),
                ..composer_action
            };
    };
    panel(ui, state, contents);
    action
}

/// «Я» — человек, а не агент: чата и сессий здесь нет, зато собраны задачи всей карты.
pub fn show_user(ui: &mut Ui, state: &mut SidebarState) -> Option<SessionLink> {
    if !state.is_shown() {
        return None;
    }
    let target = SidebarTarget::user(&state.user_name);
    let mut opened = None;
    panel(ui, state, |ui, state| {
        render_header(ui, state, &target, None);
        render_tabs(ui, state, &target);
        opened = render_page(ui, state, &target);
    });
    opened
}

/// Панель рядом с картой или вместо неё, если чат развёрнут.
pub(super) fn panel(ui: &mut Ui, state: &mut SidebarState, contents: impl FnOnce(&mut Ui, &mut SidebarState)) {
    let frame = Frame::new().fill(style::BG);
    if state.full {
        egui::CentralPanel::default().frame(frame).show(ui, |ui| contents(ui, state));
        return;
    }
    let available_width = ui.available_width().max(0.0);
    let panel_id = ui.scope_id().with_salt(egui::IdSalt::new("workspace_process_sidebar"));
    let minimum_width = available_width.min(320.0);
    let maximum_width = available_width.min(720.0).max(minimum_width);
    Panel::left("workspace_process_sidebar")
        .default_size(state.process_width.min(maximum_width))
        .size_range(minimum_width..=maximum_width)
        .resizable(true)
        .frame(frame)
        .show(ui, |ui| contents(ui, state));
    let width = egui::containers::panel::PanelState::load(ui.ctx(), panel_id)
        .map(|panel| panel.outer_rect.width())
        .unwrap_or_else(|| available_width.min(state.process_width));
    if width >= 320.0 {
        state.process_width = width.clamp(320.0, 720.0);
    }
}

/// На широком экране текст идёт колонкой посередине: длинные строки трудно читать.
fn column_rect(ui: &Ui, width: f32) -> Rect {
    let rect = ui.available_rect_before_wrap();
    rect.shrink2(Vec2::new(((rect.width() - width) / 2.0).max(0.0), 0.0))
}

pub(super) fn column<R>(ui: &mut Ui, width: f32, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let rect = column_rect(ui, width);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_width(rect.width());
        contents(ui)
    })
    .inner
}

/// Вкладки, открытые у узла: у «Я» нет чата, у Поли — своих заметок.
fn tabs(target: &SidebarTarget) -> &'static [Tab] {
    match target.kind {
        SidebarTargetKind::User => &[Tab::Tasks, Tab::Notes],
        SidebarTargetKind::Poly => &[Tab::Chat, Tab::Tasks],
        SidebarTargetKind::Department | SidebarTargetKind::Process => &[Tab::Chat, Tab::Tasks, Tab::Notes],
    }
}

fn render_page(ui: &mut Ui, state: &mut SidebarState, target: &SidebarTarget) -> Option<SessionLink> {
    let notes = state.tab == Tab::Notes;
    let width = if notes { NOTES } else { COLUMN };
    column(ui, width, |ui| {
        Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
            if notes {
                notes_view::render_tab(ui, state, &target.id);
                None
            } else {
                todo::render_tab(ui, state, &target.id)
            }
        })
        .inner
    })
}

fn render_tabs(ui: &mut Ui, state: &mut SidebarState, target: &SidebarTarget) {
    let tabs = tabs(target);
    if !tabs.contains(&state.tab) {
        state.tab = tabs[0];
    }
    let shown = state.tab;
    let row = Frame::new().inner_margin(Margin { left: 12, right: 12, top: 0, bottom: 0 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for tab in tabs {
                let open = if *tab == Tab::Tasks { state.open_todo_count(&target.id) } else { 0 };
                let text = match tab {
                    Tab::Chat => "Чат".to_owned(),
                    Tab::Tasks if open > 0 => format!("Задачи {open}"),
                    Tab::Tasks => "Задачи".to_owned(),
                    Tab::Notes => "Заметки".to_owned(),
                };
                let picked = *tab == shown;
                let color = if picked { style::TEXT } else { style::TEXT_MUTED };
                let label = Label::new(RichText::new(text).font(style::medium(13.0)).color(color)).sense(Sense::click()).selectable(false);
                let response = Frame::new().inner_margin(Margin::symmetric(8, 9)).show(ui, |ui| ui.add(label)).inner;
                if picked {
                    let line = response.rect.expand2(Vec2::new(0.0, 9.0));
                    ui.painter().hline(line.x_range(), line.bottom(), Stroke::new(2.0, style::TEXT));
                }
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    state.tab = *tab;
                }
            }
        });
    });
    style::bottom_border(ui, row.response.rect);
}

/// Автопилот виден в чате всегда: человек помнит о нём и выключает одним нажатием.
fn render_autopilot(ui: &mut Ui, state: &SidebarState, target_id: &str) -> Option<ChatAction> {
    let link = state.node_config(target_id).claude;
    if !link.enabled || !link.autopilot {
        return None;
    }
    let mut off = false;
    Frame::new().inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let text = "Автопилот включён, разрешений не спрашивает";
            ui.label(RichText::new(text).font(style::regular(12.5)).color(style::TEXT_SECONDARY));
            off = crate::app::controls::low_button(ui, "Выключить");
        });
    });
    off.then(|| ChatAction {
        id: format!("autopilot-off:{target_id}"),
        label: "Выключить".to_owned(),
        kind: ChatActionKind::AutopilotOff { target_id: target_id.to_owned() },
    })
}

/// Когда Процесс начнёт сам и кнопки для этого.
fn render_run_line(ui: &mut Ui, line: &RunLine, target_id: &str) -> Option<ChatAction> {
    let start = |label: &str| (label.to_owned(), ChatActionKind::RetryProcess { process_id: target_id.to_owned() });
    let pause = |label: &str| (label.to_owned(), ChatActionKind::TogglePause { target_id: target_id.to_owned() });
    let buttons = match line.state {
        RunState::Waiting => vec![start("Запустить"), pause("Пауза")],
        RunState::Paused => vec![pause("Продолжить"), start("Запустить один раз")],
        RunState::PausedAbove => vec![start("Запустить один раз")],
        RunState::Failed => vec![start("Повторить"), pause("Пауза")],
        RunState::Working | RunState::NoResult => Vec::new(),
    };
    let mut pressed = None;
    Frame::new().inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&line.text).font(style::regular(12.5)).color(style::TEXT_SECONDARY));
            for (label, kind) in buttons {
                if crate::app::controls::low_button(ui, &label) {
                    pressed = Some(ChatAction { id: format!("run:{target_id}:{label}"), label, kind });
                }
            }
        });
    });
    pressed
}

/// Шапка чата. У правого края по порядку: пауза, настройки, на весь экран. Возвращает нажатие паузы.
fn render_header(ui: &mut Ui, state: &mut SidebarState, target: &SidebarTarget, paused: Option<bool>) -> bool {
    let mut pause = false;
    let header = Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 14,
            right: 16,
            bottom: 12,
        })
        .show(ui, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
            let full_rect = Rect::from_min_size(egui::pos2(rect.right() - 26.0, rect.top()), Vec2::splat(26.0));
            let settings_rect = full_rect.translate(egui::vec2(-30.0, 0.0));
            let settings = ui.interact(
                settings_rect,
                ui.scope_id().with("process_settings"),
                Sense::click(),
            );
            if settings.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                ui.painter()
                    .rect_filled(settings_rect, CornerRadius::same(4), style::HOVER_BG);
            }
            style::paint_icon(
                ui,
                Rect::from_center_size(settings_rect.center(), Vec2::splat(15.0)),
                "settings",
                if settings.hovered() {
                    style::TEXT
                } else {
                    style::TEXT_DIM
                },
            );
            guide::mark(ui, &format!("gear:{}", target.id), settings_rect);
            if settings.clicked() {
                state.open_settings(target.id.clone());
            }
            settings
                .on_hover_text(target.settings_title())
                .on_hover_cursor(CursorIcon::PointingHand);

            let tree = if state.tree_hidden { ("panel-left-open", "Показать боковую панель") } else { ("panel-left-close", "Скрыть") };
            let tree_width = header_button(ui, rect.left_top(), tree.0, tree.1, rect.width() > 520.0);
            if tree_width.1 {
                state.tree_hidden = !state.tree_hidden;
            }
            let rect = rect.with_min_x(rect.left() + tree_width.0 + 8.0);
            crate::app::icons::paint_lucide_image(
                ui,
                Rect::from_center_size(
                    egui::pos2(rect.left() + 8.0, rect.center().y),
                    Vec2::splat(16.0),
                ),
                target.icon,
                style::TEXT_SECONDARY,
            );
            let full = if state.full { ("minimize-2", "Вернуть карту") } else { ("maximize-2", "На весь экран") };
            if header_button(ui, full_rect.min, full.0, full.1, false).1 {
                state.full = !state.full;
                // После возврата карты панель остаётся на виду.
                state.pinned = true;
            }
            let mut buttons_left = settings_rect.left();
            // Паузу держат Отделы и Процессы: у Поли и «Я» своей работы по Запросу нет.
            let works = matches!(target.kind, SidebarTargetKind::Department | SidebarTargetKind::Process);
            if let Some(paused) = paused.filter(|_| works) {
                buttons_left -= 30.0;
                let (icon, hint) = if paused { ("play", "Продолжить работу") } else { ("pause", "Пауза") };
                pause = header_button(ui, egui::pos2(buttons_left, rect.top()), icon, hint, false).1;
            }
            let code = target.code();
            let code_width = code.as_ref().map_or(0.0, |code| {
                ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(code.clone(), style::mono(11.0), style::TEXT_DIM)
                        .size()
                        .x
                })
            });
            let code_gap = if code.is_some() { 8.0 } else { 0.0 };
            let name_rect = Rect::from_min_max(
                egui::pos2(rect.left() + 24.0, rect.top()),
                egui::pos2(
                    (buttons_left - 10.0 - code_width - code_gap).max(rect.left() + 24.0),
                    rect.bottom(),
                ),
            );
            text::paint_single_line(
                ui,
                name_rect,
                &target.name,
                style::semibold(14.0),
                style::TEXT,
            );
            if let Some(code) = code {
                text::paint_single_line_right(
                    ui,
                    Rect::from_min_max(
                        egui::pos2(buttons_left - 10.0 - code_width, rect.top()),
                        egui::pos2(buttons_left - 10.0, rect.bottom()),
                    ),
                    code,
                    style::mono(11.0),
                    style::TEXT_DIM,
                );
            }
        });
    style::bottom_border(ui, header.response.rect);
    pause
}

/// Кнопка шапки: иконка и, если есть место, подпись. Возвращает ширину и нажатие.
pub(super) fn header_button(ui: &mut Ui, at: egui::Pos2, icon: &str, hint: &str, labelled: bool) -> (f32, bool) {
    let font = style::regular(12.5);
    let label = if labelled { ui.fonts_mut(|fonts| fonts.layout_no_wrap(hint.to_owned(), font.clone(), style::TEXT).size().x) + 8.0 } else { 0.0 };
    let rect = Rect::from_min_size(at, Vec2::new(26.0 + label, 26.0));
    let response = ui.interact(rect, ui.scope_id().with(("header", hint)), Sense::click());
    let color = if response.hovered() { style::TEXT } else { style::TEXT_DIM };
    if response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(4), style::HOVER_BG);
    }
    style::paint_icon(ui, Rect::from_center_size(at + Vec2::splat(13.0), Vec2::splat(15.0)), icon, color);
    if labelled {
        ui.painter().text(at + Vec2::new(26.0, 13.0), egui::Align2::LEFT_CENTER, hint, font, color);
    }
    let label = hint.to_owned();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    (rect.width(), response.on_hover_text(hint).on_hover_cursor(CursorIcon::PointingHand).clicked())
}

fn render_description(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
) -> Option<(String, String)> {
    let mut saved = None;
    let section = Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 12,
            right: 16,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let (head_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
            text::paint_single_line(
                ui,
                Rect::from_min_size(head_rect.min, Vec2::new(head_rect.width() - 30.0, 22.0)),
                "ОПИСАНИЕ",
                style::semibold(11.0),
                style::TEXT_DIM,
            );
            let edit_rect = Rect::from_min_size(
                egui::pos2(head_rect.right() - 22.0, head_rect.top()),
                Vec2::splat(22.0),
            );
            let edit = ui.interact(
                edit_rect,
                ui.scope_id().with("edit_process_description"),
                Sense::click(),
            );
            if edit.hovered() || state.editing_description {
                ui.painter()
                    .rect_filled(edit_rect, CornerRadius::same(4), style::HOVER_BG);
            }
            if edit.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            style::paint_icon(
                ui,
                Rect::from_center_size(edit_rect.center(), Vec2::splat(13.0)),
                if state.editing_description {
                    "check"
                } else {
                    "pencil"
                },
                if state.editing_description || edit.hovered() {
                    style::TEXT
                } else {
                    style::TEXT_DIM
                },
            );
            let tooltip = if state.editing_description {
                "Сохранить описание"
            } else {
                "Редактировать описание"
            };
            edit.clone().on_hover_text(tooltip);

            let mut save = edit.clicked() && state.editing_description;
            if edit.clicked() && !state.editing_description {
                state.begin_description_edit(&target.description);
            }

            if state.editing_description {
                let edit_frame = Frame::new()
                    .fill(style::EDIT_BG)
                    .stroke(Stroke::new(1.0, style::EDIT_BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin {
                        left: 8,
                        top: 6,
                        right: 8,
                        bottom: 6,
                    })
                    .show(ui, |ui| {
                        ui.add_sized(
                            Vec2::new(ui.available_width(), 46.0),
                            TextEdit::multiline(&mut state.description_input)
                                .frame(Frame::NONE)
                                .font(style::regular(12.5))
                                .text_color(style::AGENT_TEXT)
                                .desired_width(f32::INFINITY),
                        )
                    });
                let response = edit_frame.inner;
                save |= response.has_focus()
                    && ui.input(|input| input.key_pressed(Key::Enter) && input.modifiers.command);
            } else {
                let placeholder = match target.kind {
                    SidebarTargetKind::Department => "Добавьте краткое описание Отдела.",
                    SidebarTargetKind::Process => "Добавьте краткое описание Процесса.",
                    SidebarTargetKind::Poly => "Добавьте краткое описание Поли.",
                    SidebarTargetKind::User => "",
                };
                let (value, color) = if target.description.is_empty() {
                    (placeholder, style::TEXT_DIM)
                } else {
                    (target.description.as_str(), style::TEXT_SECONDARY)
                };
                ui.add(
                    Label::new(
                        RichText::new(value)
                            .font(style::regular(12.5))
                            .line_height(Some(18.125))
                            .color(color),
                    )
                    .wrap(),
                );
            }
            if save {
                saved = Some((target.id.clone(), state.save_description()));
            }
        });
    style::bottom_border(ui, section.response.rect);
    saved
}

/// Единственная живая строка статуса под перепиской.
fn render_live_line(ui: &mut Ui, value: &str) -> Response {
    ui.label(
        RichText::new(value)
            .font(style::regular(12.5))
            .color(style::TEXT_MUTED),
    )
}

/// Одна красная строка, если кто-то из прямых детей ждёт. Остальные состояния в чат не выводятся.
fn render_waiting(ui: &mut Ui, children: &[SupervisorChild]) {
    let Some(line) = waiting_line(children) else {
        return;
    };
    Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 0,
            right: 16,
            bottom: 8,
        })
        .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
            text::paint_single_line(
                ui,
                rect,
                &line,
                style::regular(12.5),
                Theme::dark().status_deficit,
            );
            response.on_hover_text(line);
        });
}

fn waiting_line(children: &[SupervisorChild]) -> Option<String> {
    let names: Vec<String> = children
        .iter()
        .filter(|child| child.waiting)
        .map(|child| format!("«{}»", child.name))
        .collect();
    match names.len() {
        0 => None,
        1 => Some(format!("{} ждёт", names[0])),
        _ => Some(format!("{} ждут", names.join(", "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_line_names_only_waiting_children() {
        let child = |name: &str, waiting| SupervisorChild {
            id: name.to_owned(),
            name: name.to_owned(),
            kind: polygram_core::NodeKind::Process,
            status: String::new(),
            waiting,
        };
        assert_eq!(waiting_line(&[child("Касса", false)]), None);
        assert_eq!(
            waiting_line(&[child("Склад", true), child("Касса", false)]).as_deref(),
            Some("«Склад» ждёт")
        );
        assert_eq!(
            waiting_line(&[child("Склад", true), child("Касса", true)]).as_deref(),
            Some("«Склад», «Касса» ждут")
        );
    }

    #[test]
    fn saved_panel_width_is_clamped_to_available_window() {
        for available in [400.0, 640.0, 1000.0] {
            let context = egui::Context::default();
            let mut state = SidebarState::default();
            state.pinned = true;
            state.process_width = 720.0;
            let target = SidebarTarget::poly();
            let voice_data = crate::app::voice::VoicePanelData {
                working: false,
                status_title: String::new(),
                button_status: "Начать разговор".to_owned(),
                ..Default::default()
            };
            let mut measured_available = 0.0;
            let mut output = context.run_ui(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    ui.allocate_ui(Vec2::new(available, 800.0), |ui| {
                        measured_available = ui.available_width();
                        let _ = show(ui, &mut state, &target, &voice_data, &[], &[], false, None, None, false, false, None, &Default::default());
                    });
                });
            });
            output.textures_delta.clear();
            assert_eq!(measured_available, available);
            assert!(
                state.process_width <= available,
                "panel exceeds available width {available}: {}",
                state.process_width
            );
        }
    }
}

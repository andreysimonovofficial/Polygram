//! Навигация по сессиям внутри чата: текущая сессия, список, поиск и архив.

use egui::{
    Align, Color32, CursorIcon, Frame, Layout, Margin, RichText, Sense, TextEdit, Ui, Vec2,
};
use polygram_canvas::Theme;

use super::{
    model::AGENT_ROOT_ID,
    sessions::{ChatSession, SessionLink, SessionStatus, NEW_TITLE},
    state::SidebarState,
    style, text,
};

const NO_SESSIONS: &str = "Сессий пока нет";

/// Подпись и цвет по приоритету: ошибка → пауза → ожидает → в процессе.
/// Завершённая сессия не индицируется: других цветов и статусов правила не задают.
pub fn status_view(status: SessionStatus, paused: bool) -> Option<(&'static str, Color32)> {
    let theme = Theme::dark();
    Some(match status {
        SessionStatus::Done => return None,
        SessionStatus::Error => ("Ошибка", theme.status_deficit),
        status if status.is_open() && paused => ("На паузе", theme.text_dim),
        SessionStatus::AwaitingHuman => ("Ожидает", theme.status_deficit),
        SessionStatus::Running => ("В процессе", theme.status_running),
    })
}

fn time_label(session: &ChatSession) -> String {
    match (&session.started, &session.finished) {
        (started, _) if started.is_empty() => String::new(),
        (started, Some(finished)) if started != finished => {
            // Дата конца повторяется, только если цикл перешёл через полночь.
            let same_day = started.get(..10) == finished.get(..10);
            let end = if same_day {
                finished.get(11..).unwrap_or(finished)
            } else {
                finished
            };
            format!("{started}–{end}")
        }
        (started, _) => started.clone(),
    }
}

fn details(session: &ChatSession, paused: bool) -> String {
    let mut parts: Vec<String> = status_view(session.status, paused)
        .map(|(label, _)| label.to_owned())
        .into_iter()
        .collect();
    parts.push(session.initiator.title());
    let time = time_label(session);
    if !time.is_empty() {
        parts.push(time);
    }
    parts.join(" · ")
}

/// Строка сессий под заголовком каждого чата, даже если сессий ещё нет.
/// Возвращает переход в исходную сессию.
pub fn render_bar(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    paused: bool,
) -> Option<SessionLink> {
    let session = state.shown_session(target_id).cloned();
    let count = state.chat_sessions(target_id).len();
    let mut open_source = None;
    Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 0,
            right: 16,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if state.session_list_open {
                        "Закрыть список".to_owned()
                    } else {
                        format!("Сессии: {count}")
                    };
                    if ui.small_button(label).clicked() {
                        state.session_list_open = !state.session_list_open;
                        state.session_query.clear();
                    }
                    // Новую сессию вручную начинают только у Поли.
                    if target_id == AGENT_ROOT_ID && ui.small_button(NEW_TITLE).clicked() {
                        state.start_poly_session();
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        if let Some(session) = &session {
                            render_summary(ui, session, paused, style::TEXT);
                        } else {
                            ui.label(
                                RichText::new(NO_SESSIONS)
                                    .font(style::regular(12.0))
                                    .color(style::TEXT_DIM),
                            );
                        }
                    });
                });
            });
            if let Some(source) = session.as_ref().and_then(|session| session.source.as_ref()) {
                if let Some(origin) = state.session(&source.target_id, &source.session_id) {
                    let title = format!("Из сессии «{}»", origin.title);
                    if ui
                        .add(
                            egui::Button::new(RichText::new(title).font(style::regular(11.0)))
                                .small()
                                .truncate(),
                        )
                        .clicked()
                    {
                        open_source = Some(source.clone());
                    }
                }
            }
        });
    open_source
}

fn render_summary(ui: &mut Ui, session: &ChatSession, paused: bool, color: Color32) {
    // Без статуса места под точку нет: название начинается от левого края.
    if let Some((_, color)) = status_view(session.status, paused) {
        let (dot, _) = ui.allocate_exact_size(Vec2::new(10.0, 30.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.0, color);
    }
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(0.0), 30.0),
        Sense::hover(),
    );
    let (top, bottom) = area.split_top_bottom_at_fraction(0.55);
    text::paint_single_line(ui, top, &session.title, style::medium(12.0), color);
    text::paint_single_line(
        ui,
        bottom,
        &details(session, paused),
        style::regular(10.5),
        style::TEXT_DIM,
    );
}

/// Список сессий только этого чата: новые сверху, архив свёрнут внизу.
pub fn render_list(ui: &mut Ui, state: &mut SidebarState, target_id: &str, paused: bool) {
    if state.chat_sessions(target_id).is_empty() {
        ui.label(RichText::new(NO_SESSIONS).color(style::TEXT_DIM));
        return;
    }
    ui.add(
        TextEdit::singleline(&mut state.session_query)
            .id(egui::Id::new(("session_search", target_id)))
            .desired_width(ui.available_width())
            .hint_text("Найти сессию..."),
    );
    let query = state.session_query.trim().to_lowercase();
    let shown = state
        .shown_session(target_id)
        .map(|session| session.id.clone());
    let (archived, active): (Vec<ChatSession>, Vec<ChatSession>) = state
        .chat_sessions(target_id)
        .iter()
        .rev()
        .filter(|session| query.is_empty() || session.title.to_lowercase().contains(&query))
        .cloned()
        .partition(|session| session.archived);
    if active.is_empty() && archived.is_empty() {
        ui.label(RichText::new("Ничего не найдено").color(style::TEXT_DIM));
        return;
    }
    let mut open = None;
    let mut restore = None;
    for session in &active {
        if render_row(ui, session, paused, shown.as_deref()) {
            open = Some(session.id.clone());
        }
    }
    if !archived.is_empty() {
        // Поиск раскрывает архив, чтобы найденное было видно сразу.
        egui::CollapsingHeader::new(format!("Архив: {}", archived.len()))
            .id_salt(("session_archive", target_id))
            .open((!query.is_empty()).then_some(true))
            .show(ui, |ui| {
                for session in &archived {
                    // Высота строки задана явно: иначе она займёт всё место до низа чата.
                    let size = Vec2::new(ui.available_width(), 38.0);
                    let layout = Layout::right_to_left(Align::Center);
                    ui.allocate_ui_with_layout(size, layout, |ui| {
                        if ui.small_button("Вернуть").clicked() {
                            restore = Some(session.id.clone());
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            if render_row(ui, session, paused, shown.as_deref()) {
                                open = Some(session.id.clone());
                            }
                        });
                    });
                }
            });
    }
    if let Some(id) = restore {
        state.restore_session(target_id, &id);
    }
    if let Some(id) = open {
        state.view_session(target_id, &id);
    }
}

fn render_row(ui: &mut Ui, session: &ChatSession, paused: bool, shown: Option<&str>) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(0.0), 38.0),
        Sense::click(),
    );
    let response = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(&session.title);
    let selected = shown == Some(session.id.as_str());
    if selected || response.hovered() {
        ui.painter().rect_filled(rect, 4.0, style::HOVER_BG);
    }
    let mut content = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(6.0, 4.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    let color = if selected {
        style::TEXT
    } else {
        style::TEXT_SECONDARY
    };
    render_summary(&mut content, session, paused, color);
    response.clicked()
}

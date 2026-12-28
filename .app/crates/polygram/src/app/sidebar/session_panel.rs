//! Навигация по сессиям внутри чата: текущая сессия, список, поиск и архив.

use egui::{
    Align, Color32, CursorIcon, Frame, Layout, Margin, Rect, RichText, Sense, TextEdit, Ui, Vec2,
};
use egui_lucide::Lucide;
use polygram_canvas::Theme;

use crate::app::controls;

use super::{
    model::AGENT_ROOT_ID,
    sessions::{ChatSession, SessionLink, SessionStatus, NEW_TITLE},
    state::SidebarState,
    style, text, usage_panel,
};

const NO_SESSIONS: &str = "Сессий пока нет";
const BAR_HEIGHT: f32 = 28.0;
const ROW_HEIGHT: f32 = 34.0;

/// Цвет точки по приоритету: ошибка → пауза → ожидает → в процессе. Подписи статуса нет.
/// Завершённая сессия не индицируется: других цветов правила не задают.
pub fn status_color(status: SessionStatus, paused: bool) -> Option<Color32> {
    let theme = Theme::dark();
    Some(match status {
        SessionStatus::Done => return None,
        SessionStatus::Error => theme.status_deficit,
        status if status.is_open() && paused => theme.text_dim,
        SessionStatus::AwaitingHuman => theme.status_deficit,
        SessionStatus::Running => theme.status_running,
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

fn details(session: &ChatSession) -> String {
    let initiator = session.initiator.title();
    match time_label(session) {
        time if time.is_empty() => initiator,
        time => format!("{initiator} · {time}"),
    }
}

/// Одна строка сессии вверху каждого чата, даже если сессий ещё нет. Подробности — при
/// наведении, список — по нажатию. Возвращает переход в исходную сессию.
pub fn render_bar(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    paused: bool,
    meter: &usage_panel::Meter,
) -> (Option<SessionLink>, Option<usage_panel::Press>) {
    let session = state.shown_session(target_id).cloned();
    let (mut open_source, mut usage) = (None, None);
    Frame::new()
        .inner_margin(Margin {
            left: 8,
            top: 10,
            right: 16,
            bottom: 6,
        })
        .show(ui, |ui| {
            let size = Vec2::new(ui.available_width(), BAR_HEIGHT);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                // Человеку новая сессия не нужна: каждое сообщение ему и так начинает свою.
                let agent = target_id == AGENT_ROOT_ID || !state.node_entity(target_id).is_person();
                if agent && controls::button(ui, Some(Lucide::Plus), NEW_TITLE).clicked() {
                    state.start_session(target_id);
                }
                if let Some(session) = session.as_ref().filter(|_| agent) {
                    usage = usage_panel::render(ui, session, meter, state.answers(target_id, &session.id) > 0);
                }
                let size = Vec2::new(ui.available_width().max(0.0), BAR_HEIGHT);
                let Some(session) = &session else {
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let rect = rect.shrink2(Vec2::new(8.0, 0.0));
                    text::paint_single_line(
                        ui,
                        rect,
                        NO_SESSIONS,
                        style::regular(12.5),
                        style::TEXT_DIM,
                    );
                    return;
                };
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                if response.hovered() {
                    ui.painter().rect_filled(rect, 5.0, style::HOVER_BG);
                }
                paint_session(ui, rect, session, paused, style::TEXT_SECONDARY, false);
                if response.clicked() {
                    state.session_list_open = !state.session_list_open;
                    state.session_query.clear();
                }
                if !state.session_list_open {
                    response.on_hover_ui(|ui| open_source = render_tip(ui, state, session));
                }
            });
        });
    (open_source, usage)
}

/// Подсказка строки: запрос, кто и когда начал, откуда пришла задача.
fn render_tip(ui: &mut Ui, state: &SidebarState, session: &ChatSession) -> Option<SessionLink> {
    ui.set_max_width(320.0);
    ui.label(RichText::new(&session.title).font(style::regular(12.0)));
    ui.label(
        RichText::new(details(session))
            .font(style::regular(12.0))
            .color(style::TEXT_MUTED),
    );
    let source = session.source.as_ref()?;
    let origin = state.session(&source.target_id, &source.session_id)?;
    let title = format!("Из сессии «{}»", origin.title);
    ui.link(RichText::new(title).font(style::regular(12.0)))
        .clicked()
        .then(|| source.clone())
}

/// Точка статуса, «Сессия N» и, в списке, текст запроса.
fn paint_session(
    ui: &mut Ui,
    rect: Rect,
    session: &ChatSession,
    paused: bool,
    color: Color32,
    with_title: bool,
) {
    let mut rest = rect.shrink2(Vec2::new(8.0, 0.0));
    // Без статуса места под точку нет: номер начинается от левого края.
    if let Some(color) = status_color(session.status, paused) {
        let center = egui::pos2(rest.left() + 4.0, rest.center().y);
        ui.painter().circle_filled(center, 4.0, color);
        rest.min.x += 16.0;
    }
    if with_title {
        let figure = usage_panel::in_list(session);
        let font = style::regular(12.0);
        let size = ui.fonts_mut(|fonts| fonts.layout_no_wrap(figure.clone(), font.clone(), color).size());
        if rest.width() > size.x + 180.0 {
            ui.painter().text(rest.right_center(), egui::Align2::RIGHT_CENTER, figure, font, style::TEXT_DIM);
            rest.max.x -= size.x + 12.0;
        }
    }
    let label = session.label();
    let font = style::regular(12.5);
    let width = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(label.clone(), font.clone(), color)
            .size()
            .x
    });
    text::paint_single_line(ui, rest, label, font, color);
    rest.min.x += width + 8.0;
    if with_title && rest.width() > 0.0 {
        text::paint_single_line(
            ui,
            rest,
            &session.title,
            style::regular(12.5),
            style::TEXT_DIM,
        );
    }
}

/// Поиск видит и номер, и текст запроса.
fn matches_query(session: &ChatSession, query: &str) -> bool {
    format!("{} {}", session.label(), session.title)
        .to_lowercase()
        .contains(query)
}

/// Список сессий только этого чата: новые сверху, архив свёрнут внизу.
pub fn render_list(ui: &mut Ui, state: &mut SidebarState, target_id: &str, paused: bool) {
    if state.chat_sessions(target_id).is_empty() {
        return;
    }
    ui.add(
        TextEdit::singleline(&mut state.session_query)
            .id(egui::Id::new(("session_search", target_id)))
            .desired_width(ui.available_width())
            .margin(Margin::symmetric(10, 6))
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
        .filter(|session| matches_query(session, &query))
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
        egui::CollapsingHeader::new(format!("Архив: {}", archived.len())).icon(controls::fold)
            .id_salt(("session_archive", target_id))
            .open((!query.is_empty()).then_some(true))
            .show(ui, |ui| {
                for session in &archived {
                    // Высота строки задана явно: иначе она займёт всё место до низа чата.
                    let size = Vec2::new(ui.available_width(), ROW_HEIGHT);
                    let layout = Layout::right_to_left(Align::Center);
                    ui.allocate_ui_with_layout(size, layout, |ui| {
                        if controls::low_button(ui, "Вернуть") {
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
        Vec2::new(ui.available_width().max(0.0), ROW_HEIGHT),
        Sense::click(),
    );
    let response = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{}\n{}", session.title, details(session)));
    let selected = shown == Some(session.id.as_str());
    if selected || response.hovered() {
        ui.painter().rect_filled(rect, 4.0, style::HOVER_BG);
    }
    let color = if selected {
        style::TEXT
    } else {
        style::TEXT_SECONDARY
    };
    paint_session(ui, rect, session, paused, color, true);
    response.clicked()
}

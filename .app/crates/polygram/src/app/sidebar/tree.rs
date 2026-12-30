//! Левая панель древа: поиск, строки объектов и раскрытие иерархии.

use egui::{
    containers::Panel, Align2, Color32, CornerRadius, CursorIcon, Frame, Margin, Rect, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};
use polygram_core::ObjectGeom;

use super::{
    model::{build_tree, flatten_visible, SidebarNode, SidebarNodeKind, NOTES_ID},
    state::SidebarState,
    style, text,
};
use crate::app::{controls, guide};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeAction {
    pub object_id: String,
    pub kind: SidebarNodeKind,
}

pub fn show(ui: &mut Ui, state: &mut SidebarState, objects: &[ObjectGeom]) -> Option<TreeAction> {
    if state.tree_hidden || !state.pinned && !state.tree_preview && !state.covers_map() {
        return None;
    }
    let panel_id = ui
        .scope_id()
        .with_salt(egui::IdSalt::new("workspace_tree_sidebar"));
    let available_width = ui.available_width().max(0.0);
    let mut action = None;
    let response = Panel::left("workspace_tree_sidebar")
        .default_size(state.tree_width)
        .size_range(160.0..=640.0)
        .resizable(true)
        .frame(
            Frame::new()
                .fill(style::BG)
                .inner_margin(Margin::same(0))
                .outer_margin(Margin::same(0)),
        )
        .show(ui, |ui| {
            let top = Frame::new()
                .inner_margin(Margin {
                    left: 12,
                    top: 12,
                    right: 12,
                    bottom: 10,
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        render_pin(ui, state);
                        render_search(ui, state);
                    });
                });
            style::bottom_border(ui, top.response.rect);

            egui::ScrollArea::vertical()
                .id_salt("workspace_tree_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin {
                            left: 8,
                            top: 10,
                            right: 8,
                            bottom: 10,
                        })
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let waits = state.waiting().len();
                            if waits > 0
                                && line(ui, state, false, "bell", "Ждут Вас", &waits.to_string())
                            {
                                action = Some(TreeAction {
                                    object_id: String::new(),
                                    kind: SidebarNodeKind::Waiting,
                                });
                            }
                            if line(
                                ui,
                                state,
                                state.shows(NOTES_ID),
                                "notebook-pen",
                                "Заметки",
                                "",
                            ) {
                                action = Some(TreeAction {
                                    object_id: NOTES_ID.to_owned(),
                                    kind: SidebarNodeKind::Screen,
                                });
                            }
                            ui.add_space(8.0);
                            // Совещания стоят над древом: они не входят в иерархию.
                            if let Some(id) = render_meetings(ui, state) {
                                action = Some(TreeAction {
                                    object_id: id,
                                    kind: SidebarNodeKind::Meeting,
                                });
                            }
                            ui.add_space(8.0);
                            let tree = build_tree(objects, &state.user_name);
                            let rows = flatten_visible(&tree, &state.query, &state.expanded);
                            for row in rows {
                                let row_action = render_row(ui, state, row);
                                if row_action == Some(RowAction::Select)
                                    && state.meeting_draft.is_some()
                                {
                                    check(state, row.node);
                                    continue;
                                }
                                if let Some(row_action) = row_action {
                                    if let Some(selected) = apply_row_action(
                                        state,
                                        row.node,
                                        row.has_children,
                                        &state.query.clone(),
                                        row_action,
                                    ) {
                                        action = Some(selected);
                                    }
                                }
                            }
                        });
                });
        });
    let width = egui::containers::panel::PanelState::load(ui.ctx(), panel_id)
        .map(|panel| panel.outer_rect.width())
        .unwrap_or_else(|| available_width.min(state.tree_width));
    if width >= 160.0 {
        state.tree_width = width.clamp(160.0, 640.0);
    }
    action
}

fn render_pin(ui: &mut Ui, state: &mut SidebarState) {
    let hint = if state.pinned {
        "Открепить боковую панель"
    } else {
        "Закрепить боковую панель"
    };
    if controls::toggle(ui, egui_lucide::Lucide::Pin, hint, state.pinned).clicked() {
        state.pinned = !state.pinned;
    }
}

fn render_search(ui: &mut Ui, state: &mut SidebarState) {
    controls::search(ui, &mut state.query, "Поиск по структуре");
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RowAction {
    Select,
    Toggle,
}

fn apply_row_action(
    state: &mut SidebarState,
    node: &SidebarNode,
    has_children: bool,
    query: &str,
    action: RowAction,
) -> Option<TreeAction> {
    match action {
        RowAction::Toggle => {
            if has_children && query.trim().is_empty() {
                if !state.expanded.insert(node.id.clone()) {
                    state.expanded.remove(&node.id);
                }
            }
            None
        }
        RowAction::Select => {
            state.selected_tree = Some(node.id.clone());
            Some(TreeAction {
                object_id: node.id.clone(),
                kind: node.kind,
            })
        }
    }
}

/// В Совещание зовут отделы и процессы любого уровня.
fn invited(node: &SidebarNode) -> bool {
    !matches!(node.kind, SidebarNodeKind::User | SidebarNodeKind::Agent)
}

fn check(state: &mut SidebarState, node: &SidebarNode) {
    let Some(draft) = state.meeting_draft.as_mut().filter(|_| invited(node)) else {
        return;
    };
    if draft.members.contains(&node.id) {
        draft.members.retain(|id| *id != node.id);
    } else {
        draft.members.push(node.id.clone());
    }
}

/// Строка над древом: экран и число тех, кто ждёт человека.
fn line(
    ui: &mut Ui,
    state: &SidebarState,
    selected: bool,
    icon_name: &str,
    name: &str,
    right: &str,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), style::ROW_HEIGHT),
        Sense::click(),
    );
    let active = selected || response.hovered();
    if active {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            if selected {
                style::HOVER_BG
            } else {
                style::INPUT_BG
            },
        );
    }
    if selected {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
    }
    let icon = Rect::from_center_size(
        egui::pos2(rect.left() + 15.0, rect.center().y),
        Vec2::splat(14.0),
    );
    style::paint_icon(ui, icon, icon_name, style::TEXT_SECONDARY);
    let label = Rect::from_min_max(
        egui::pos2(icon.right() + 6.0, rect.top()),
        rect.max - Vec2::new(if right.is_empty() { 8.0 } else { 50.0 }, 0.0),
    );
    text::paint_single_line(
        ui,
        label,
        name,
        style::medium(14.0),
        if active {
            style::TEXT
        } else {
            style::TEXT_MUTED
        },
    );
    if !right.is_empty() {
        let place = Rect::from_min_max(
            egui::pos2(rect.right() - 50.0, rect.top()),
            rect.max - Vec2::new(8.0, 0.0),
        );
        text::paint_single_line_right(ui, place, right, style::semibold(12.0), style::TEXT);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    // Пока отмечают состав Совещания, древо занято галочками.
    response.on_hover_cursor(CursorIcon::PointingHand).clicked() && state.meeting_draft.is_none()
}

/// Под этим именем древо помнит, что список Совещаний раскрыт.
pub(super) const MEETINGS: &str = "meetings";
pub(super) const ARCHIVE: &str = "meetings-archive";

/// Точка у Совещания: красная — ждёт человека, белая — обсуждение закончено.
fn meeting_dot(
    state: &SidebarState,
    meeting: &crate::app::meetings::Meeting,
) -> Option<(Color32, &'static str)> {
    if meeting.archived {
        return None;
    }
    if state.meeting_waits(meeting) {
        return Some((style::LIVE_RED, "Ждёт Вас"));
    }
    state
        .unread
        .contains(&meeting.id)
        .then_some((Color32::WHITE, "Обсуждение закончено"))
}

/// Список «Совещания» над древом, новые сверху. Свёрнут, пока его не раскроют. Возвращает выбранное.
fn render_meetings(ui: &mut Ui, state: &mut SidebarState) -> Option<String> {
    const PLUS: f32 = 24.0;
    let query = state.query.trim().to_lowercase();
    // Поиск раскрывает список, чтобы найденное было видно сразу.
    let open = !query.is_empty() || state.expanded.contains(MEETINGS);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), style::ROW_HEIGHT),
        Sense::click(),
    );
    let hovered = response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), style::INPUT_BG);
    }
    let arrow = Rect::from_center_size(
        egui::pos2(rect.left() + 15.0, rect.center().y),
        Vec2::splat(14.0),
    );
    style::paint_icon(
        ui,
        arrow,
        if open {
            "chevron-down"
        } else {
            "chevron-right"
        },
        style::TEXT_SECONDARY,
    );
    let title = Rect::from_min_max(
        egui::pos2(arrow.right() + 6.0, rect.top()),
        rect.max - Vec2::new(PLUS + 22.0, 0.0),
    );
    text::paint_single_line(
        ui,
        title,
        "Совещания",
        style::medium(14.0),
        if hovered {
            style::TEXT
        } else {
            style::TEXT_MUTED
        },
    );
    // Свёрнутый список показывает точку за все Совещания внутри.
    let dots = || {
        state
            .meetings
            .values()
            .filter_map(|meeting| meeting_dot(state, meeting))
    };
    let inside = dots()
        .find(|(color, _)| *color == style::LIVE_RED)
        .or_else(|| dots().next())
        .filter(|_| !open);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Совещания"));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() && !state.expanded.remove(MEETINGS) {
        state.expanded.insert(MEETINGS.to_owned());
    }
    if let Some((color, hint)) = inside {
        ui.painter().circle_filled(
            egui::pos2(rect.right() - PLUS - 11.0, rect.center().y),
            3.0,
            color,
        );
        response.on_hover_text(hint);
    }
    let place = Rect::from_center_size(
        egui::pos2(rect.right() - 3.0 - PLUS / 2.0, rect.center().y),
        Vec2::splat(PLUS),
    );
    let mut area = ui.new_child(egui::UiBuilder::new().max_rect(place));
    let free = state.meeting_draft.is_none();
    if area
        .add_enabled_ui(free, |ui| {
            controls::square(ui, egui_lucide::Lucide::Plus, "Новое совещание", PLUS)
        })
        .inner
        .clicked()
    {
        state.pick_meeting(None);
    }
    if !open {
        return None;
    }
    if state.meetings.is_empty() {
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), style::ROW_HEIGHT),
            Sense::hover(),
        );
        text::paint_single_line(
            ui,
            rect.with_min_x(rect.left() + 28.0),
            "Совещаний пока нет",
            style::regular(12.0),
            style::TEXT_DIM,
        );
    }
    let mut opened = None;
    let found =
        |meeting: &&crate::app::meetings::Meeting| meeting.topic.to_lowercase().contains(&query);
    for meeting in state
        .meetings
        .values()
        .rev()
        .filter(|meeting| !meeting.archived)
        .filter(found)
    {
        if meeting_row(ui, state, meeting) {
            opened = Some(meeting.id.clone());
        }
    }
    let archived: Vec<_> = state
        .meetings
        .values()
        .rev()
        .filter(|meeting| meeting.archived)
        .filter(found)
        .cloned()
        .collect();
    if !archived.is_empty() {
        let unfolded = !query.is_empty() || state.expanded.contains(ARCHIVE);
        if archive_row(ui, unfolded, archived.len()) && !state.expanded.remove(ARCHIVE) {
            state.expanded.insert(ARCHIVE.to_owned());
        }
        for meeting in archived.iter().filter(|_| unfolded) {
            if meeting_row(ui, state, meeting) {
                opened = Some(meeting.id.clone());
            }
        }
    }
    // Пока отмечают состав, древо занято галочками.
    opened.filter(|_| state.meeting_draft.is_none())
}

/// Одно Совещание в списке. `true` — его открывают.
fn meeting_row(ui: &mut Ui, state: &SidebarState, meeting: &crate::app::meetings::Meeting) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), style::ROW_HEIGHT),
        Sense::click(),
    );
    let selected =
        state.meeting_draft.is_none() && state.selected_tree.as_deref() == Some(&meeting.id);
    let active = selected || response.hovered();
    if active {
        let fill = if selected {
            style::HOVER_BG
        } else {
            style::INPUT_BG
        };
        ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    }
    if selected {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
    }
    let icon = Rect::from_center_size(
        egui::pos2(rect.left() + 35.0, rect.center().y),
        Vec2::splat(14.0),
    );
    style::paint_icon(ui, icon, "users", style::TEXT_SECONDARY);
    let dot = meeting_dot(state, meeting);
    let label = Rect::from_min_max(
        egui::pos2(icon.right() + 6.0, rect.top()),
        rect.max - Vec2::new(if dot.is_some() { 20.0 } else { 8.0 }, 0.0),
    );
    text::paint_single_line(
        ui,
        label,
        &meeting.topic,
        style::medium(14.0),
        if active {
            style::TEXT
        } else {
            style::TEXT_MUTED
        },
    );
    let name = meeting.topic.clone();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let clicked = response.clicked();
    if let Some((color, hint)) = dot {
        ui.painter()
            .circle_filled(egui::pos2(rect.right() - 11.0, rect.center().y), 3.0, color);
        response.on_hover_text(hint);
    }
    clicked
}

/// Сворачивает и раскрывает архив Совещаний.
fn archive_row(ui: &mut Ui, unfolded: bool, count: usize) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), style::ROW_HEIGHT),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), style::INPUT_BG);
    }
    let arrow = Rect::from_center_size(
        egui::pos2(rect.left() + 35.0, rect.center().y),
        Vec2::splat(14.0),
    );
    style::paint_icon(
        ui,
        arrow,
        if unfolded {
            "chevron-down"
        } else {
            "chevron-right"
        },
        style::TEXT_SECONDARY,
    );
    let name = format!("Архив: {count}");
    let label = Rect::from_min_max(
        egui::pos2(arrow.right() + 6.0, rect.top()),
        rect.max - Vec2::new(8.0, 0.0),
    );
    text::paint_single_line(
        ui,
        label,
        &name,
        style::medium(14.0),
        if response.hovered() {
            style::TEXT
        } else {
            style::TEXT_MUTED
        },
    );
    response.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Красная точка — ждёт человека, белая — новый ответ. Свёрнутая ветвь показывает точку за всех внутри.
fn dot(state: &SidebarState, node: &SidebarNode, folded: bool) -> Option<(Color32, &'static str)> {
    fn any(node: &SidebarNode, folded: bool, test: &dyn Fn(&str) -> bool) -> bool {
        test(&node.id) || folded && node.children.iter().any(|child| any(child, true, test))
    }
    if any(node, folded, &|id| state.waits_for_me(id)) {
        return Some((style::LIVE_RED, "Ждёт Вас"));
    }
    any(node, folded, &|id| state.unread.contains(id)).then_some((Color32::WHITE, "Новый ответ"))
}

fn render_row(
    ui: &mut Ui,
    state: &SidebarState,
    row: super::model::FlatSidebarNode<'_>,
) -> Option<RowAction> {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, style::ROW_HEIGHT), Sense::click_and_drag());
    guide::mark(ui, &format!("row:{}", row.node.id), rect);
    // В открытое Совещание Отдел или Процесс можно перетащить.
    let in_meeting = state.meeting_draft.is_none()
        && state
            .selected_tree
            .as_ref()
            .is_some_and(|id| state.meetings.contains_key(id));
    if in_meeting && invited(row.node) && response.dragged() {
        response.dnd_set_drag_payload(super::state::Dragged {
            id: row.node.id.clone(),
            name: row.node.name.clone(),
        });
        if let Some(at) = ui.ctx().pointer_interact_pos() {
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("dragged_node"),
            ));
            painter.text(
                at + Vec2::new(14.0, 0.0),
                Align2::LEFT_CENTER,
                &row.node.name,
                style::medium(14.0),
                style::TEXT,
            );
        }
    }
    let selected = state.meeting_draft.is_none()
        && state.selected_tree.as_deref() == Some(row.node.id.as_str());
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if selected || hovered {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            if selected {
                style::HOVER_BG
            } else {
                style::INPUT_BG
            },
        );
    }
    if selected {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
    }

    let padding_left = 8.0 + row.depth as f32 * 16.0;
    let mut x = rect.left() + padding_left;
    let center_y = rect.center().y;
    let mut chevron_clicked = false;
    if row.has_children {
        let chevron_rect = Rect::from_center_size(egui::pos2(x + 7.0, center_y), Vec2::splat(14.0));
        let chevron = ui.interact(
            chevron_rect,
            ui.scope_id().with(("tree_chevron", &row.node.id)),
            Sense::click(),
        );
        if chevron.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        style::paint_icon(
            ui,
            chevron_rect,
            if row.expanded {
                "chevron-down"
            } else {
                "chevron-right"
            },
            style::TEXT_DIM,
        );
        chevron_clicked = chevron.clicked();
    }
    x += 14.0 + 6.0;
    let icon_rect = Rect::from_center_size(egui::pos2(x + 7.0, center_y), Vec2::splat(14.0));
    match state.meeting_draft.as_ref().filter(|_| invited(row.node)) {
        Some(draft) if draft.members.contains(&row.node.id) => {
            ui.painter()
                .rect_filled(icon_rect, CornerRadius::same(4), Color32::WHITE);
            style::paint_icon(ui, icon_rect.shrink(1.5), "check", style::BG);
        }
        Some(_) => {
            ui.painter().rect_stroke(
                icon_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, style::TEXT_DIM),
                StrokeKind::Inside,
            );
        }
        None => crate::app::icons::paint_lucide_image(
            ui,
            icon_rect,
            row.node.icon,
            style::TEXT_SECONDARY,
        ),
    }
    x += 14.0 + 6.0;

    let code_width = if row.node.code.is_empty() {
        0.0
    } else {
        ui.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(
                    row.node.code.clone(),
                    style::mono_medium(12.0),
                    Color32::WHITE,
                )
                .size()
                .x
        })
    };
    let dot = dot(state, row.node, row.has_children && !row.expanded);
    let label_rect = Rect::from_min_max(
        egui::pos2(x, rect.top()),
        egui::pos2(
            (rect.right() - 8.0 - code_width - 6.0 - if dot.is_some() { 12.0 } else { 0.0 }).max(x),
            rect.bottom(),
        ),
    );
    if let Some((color, hint)) = dot {
        let center = egui::pos2(
            rect.right() - 8.0 - code_width - if code_width > 0.0 { 9.0 } else { 3.0 },
            center_y,
        );
        ui.painter().circle_filled(center, 3.0, color);
        response.clone().on_hover_text(hint);
    }
    text::paint_single_line(
        ui,
        label_rect,
        &row.node.name,
        style::medium(14.0),
        if selected || hovered {
            style::TEXT
        } else {
            style::TEXT_MUTED
        },
    );
    if !row.node.code.is_empty() {
        text::paint_single_line_right(
            ui,
            Rect::from_min_max(
                egui::pos2(rect.right() - 8.0 - code_width, rect.top()),
                egui::pos2(rect.right() - 8.0, rect.bottom()),
            ),
            &row.node.code,
            style::mono_medium(12.0),
            style::TEXT_DIM,
        );
    }
    if chevron_clicked {
        Some(RowAction::Toggle)
    } else if response.clicked() {
        Some(RowAction::Select)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sidebar::model::AGENT_ROOT_ID;

    fn poly_node() -> SidebarNode {
        SidebarNode {
            id: AGENT_ROOT_ID.to_owned(),
            name: "Поли".to_owned(),
            code: String::new(),
            kind: SidebarNodeKind::Agent,
            icon: egui_lucide::Lucide::Bot,
            children: Vec::new(),
        }
    }

    #[test]
    fn selection_never_toggles_nested_list() {
        let mut state = SidebarState::default();
        let node = poly_node();
        assert!(state.expanded.contains(AGENT_ROOT_ID));
        let selected = apply_row_action(&mut state, &node, true, "", RowAction::Select);
        assert!(selected.is_some());
        assert!(state.expanded.contains(AGENT_ROOT_ID));

        let toggled = apply_row_action(&mut state, &node, true, "", RowAction::Toggle);
        assert!(toggled.is_none());
        assert!(!state.expanded.contains(AGENT_ROOT_ID));
        let _ = apply_row_action(&mut state, &node, true, "", RowAction::Select);
        assert!(!state.expanded.contains(AGENT_ROOT_ID));
    }
}

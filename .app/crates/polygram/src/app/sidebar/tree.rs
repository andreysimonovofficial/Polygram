//! Левая панель древа: поиск, строки объектов и раскрытие иерархии.

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Frame, Margin, Rect, RichText, Sense, Stroke,
    StrokeKind, TextEdit, Ui, Vec2, containers::Panel,
};
use polygram_core::ObjectGeom;

use super::{
    model::{SidebarNode, SidebarNodeKind, build_tree, flatten_visible},
    state::SidebarState,
    style, text,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeAction {
    pub object_id: String,
    pub kind: SidebarNodeKind,
}

pub fn show(ui: &mut Ui, state: &mut SidebarState, objects: &[ObjectGeom]) -> Option<TreeAction> {
    if state.tree_hidden || !state.pinned && !state.tree_preview && !state.full {
        return None;
    }
    let panel_id = ui.scope_id().with_salt(egui::IdSalt::new("workspace_tree_sidebar"));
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
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let tree = build_tree(objects, &state.user_name);
                            let rows = flatten_visible(&tree, &state.query, &state.expanded);
                            for row in rows {
                                let row_action = render_row(ui, state, row);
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
    let (rect, response) = ui.allocate_exact_size(Vec2::new(26.0, 30.0), Sense::click());
    if response.hovered() || state.pinned {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), style::HOVER_BG);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(
            1.0,
            if state.pinned {
                style::BORDER_FOCUS
            } else {
                style::BORDER
            },
        ),
        StrokeKind::Inside,
    );
    style::paint_icon(
        ui,
        Rect::from_center_size(rect.center(), Vec2::splat(14.0)),
        "pin",
        if state.pinned {
            style::TEXT
        } else {
            style::TEXT_DIM
        },
    );
    if response.clicked() {
        state.pinned = !state.pinned;
    }
    response.clone().on_hover_text(if state.pinned {
        "Открепить сайдбар"
    } else {
        "Закрепить сайдбар"
    });
}

fn render_search(ui: &mut Ui, state: &mut SidebarState) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
    let edit_rect = Rect::from_min_max(
        rect.min + Vec2::new(28.0, 0.0),
        rect.max - Vec2::new(10.0, 0.0),
    );
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), style::INPUT_BG);
    let response = ui.put(
        edit_rect,
        TextEdit::singleline(&mut state.query)
            .frame(Frame::NONE)
            .font(style::medium(12.0))
            .text_color(style::TEXT)
            .align(Align2::LEFT_CENTER)
            .hint_text(
                RichText::new("Поиск по структуре")
                    .font(style::medium(12.0))
                    .color(style::TEXT_DIM),
            ),
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(
            1.0,
            if response.has_focus() {
                style::BORDER_FOCUS
            } else {
                style::BORDER
            },
        ),
        StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 9.0 + 7.0, rect.center().y),
        Vec2::splat(14.0),
    );
    style::paint_icon(ui, icon_rect, "search", style::TEXT_DIM);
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

/// Красная точка — ждёт человека, белая — новый ответ. Свёрнутая ветвь показывает точку за всех внутри.
fn dot(state: &SidebarState, node: &SidebarNode, folded: bool) -> Option<(Color32, &'static str)> {
    fn any(node: &SidebarNode, folded: bool, test: &dyn Fn(&str) -> bool) -> bool {
        test(&node.id) || folded && node.children.iter().any(|child| any(child, true, test))
    }
    if any(node, folded, &|id| state.waits_for_me(id)) {
        return Some((style::LIVE_RED, "Ждёт тебя"));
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
        ui.allocate_exact_size(Vec2::new(width, style::ROW_HEIGHT), Sense::click());
    let selected = state.selected_tree.as_deref() == Some(row.node.id.as_str());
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
    style::paint_icon(
        ui,
        Rect::from_center_size(egui::pos2(x + 7.0, center_y), Vec2::splat(14.0)),
        row.node.icon_name(),
        style::TEXT_SECONDARY,
    );
    x += 14.0 + 6.0;

    let code_width = if row.node.code.is_empty() {
        0.0
    } else {
        ui.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(
                    row.node.code.clone(),
                    style::mono_medium(11.0),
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
        let center = egui::pos2(rect.right() - 8.0 - code_width - if code_width > 0.0 { 9.0 } else { 3.0 }, center_y);
        ui.painter().circle_filled(center, 3.0, color);
        response.clone().on_hover_text(hint);
    }
    text::paint_single_line(
        ui,
        label_rect,
        &row.node.name,
        style::medium(13.0),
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
            style::mono_medium(11.0),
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

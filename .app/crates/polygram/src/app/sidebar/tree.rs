//! Левая панель древа: поиск, строки объектов и раскрытие иерархии.

use egui::{
    containers::Panel, Align2, Color32, CornerRadius, CursorIcon, Frame, Margin, Rect, RichText,
    Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};
use polygram_core::ObjectGeom;

use super::{
    model::{build_tree, flatten_visible, SidebarNodeKind},
    state::SidebarState,
    style, text,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeAction {
    pub object_id: String,
    pub process_selected: bool,
}

pub fn show(ui: &mut Ui, state: &mut SidebarState, objects: &[ObjectGeom]) -> Option<TreeAction> {
    if !state.tree_visible {
        return None;
    }
    let mut action = None;
    Panel::left("workspace_tree_sidebar")
        .exact_size(style::TREE_WIDTH)
        .resizable(false)
        .show_separator_line(false)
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
                .show(ui, |ui| render_search(ui, state));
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
                            let tree = build_tree(objects);
                            let rows = flatten_visible(&tree, &state.query, &state.expanded);
                            for row in rows {
                                if render_row(ui, state, row) {
                                    let id = row.node.id.clone();
                                    state.selected_tree = Some(id.clone());
                                    if row.has_children && state.query.trim().is_empty() {
                                        if !state.expanded.insert(id.clone()) {
                                            state.expanded.remove(&id);
                                        }
                                    }
                                    if row.node.kind != SidebarNodeKind::Agent {
                                        action = Some(TreeAction {
                                            object_id: id,
                                            process_selected: row.node.kind
                                                == SidebarNodeKind::Process,
                                        });
                                    }
                                }
                            }
                        });
                });
            style::right_border(ui, ui.max_rect());
        });
    action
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

fn render_row(ui: &mut Ui, state: &SidebarState, row: super::model::FlatSidebarNode<'_>) -> bool {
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
    if row.has_children {
        style::paint_icon(
            ui,
            Rect::from_center_size(egui::pos2(x + 7.0, center_y), Vec2::splat(14.0)),
            if row.expanded {
                "chevron-down"
            } else {
                "chevron-right"
            },
            style::TEXT_DIM,
        );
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
    let label_rect = Rect::from_min_max(
        egui::pos2(x, rect.top()),
        egui::pos2(
            (rect.right() - 8.0 - code_width - 6.0).max(x),
            rect.bottom(),
        ),
    );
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
    response.clicked()
}

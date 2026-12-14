//! Правая часть Sidebar: шапка, описание и рабочая область выбранного Процесса.

use egui::{
    containers::Panel, CornerRadius, CursorIcon, Frame, Key, Label, Margin, Rect, RichText, Sense,
    Stroke, TextEdit, Ui, Vec2,
};
use polygram_core::{runtime::Published, ObjectGeom};

use super::{chat, execution, state::SidebarState, style, text};

pub const COMPOSER_HEIGHT: f32 = 115.0;

pub fn show(
    ui: &mut Ui,
    state: &mut SidebarState,
    published: &Published,
    log_lines: &[execution::ExecutionLine],
    request_satisfied: bool,
) {
    let Some(process_id) = state.selected_process.as_deref() else {
        return;
    };
    let Some(object) =
        published.geometry.objects.iter().find(|object| {
            object.id == process_id && object.kind == polygram_core::NodeKind::Process
        })
    else {
        return;
    };

    Panel::left("workspace_process_sidebar")
        .exact_size(style::PROCESS_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(style::BG)
                .inner_margin(Margin::same(0))
                .outer_margin(Margin::same(0)),
        )
        .show(ui, |ui| {
            render_header(ui, state, object);
            render_description(ui, state, object);
            render_chat_header(ui, object);
            let messages_height = (ui.available_height() - COMPOSER_HEIGHT).max(0.0);
            ui.allocate_ui(Vec2::new(ui.available_width(), messages_height), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("workspace_process_chat_scroll", &object.id))
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        Frame::new()
                            .inner_margin(Margin {
                                left: 16,
                                top: 4,
                                right: 16,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 10.0;
                                execution::render(ui, state, object, log_lines, request_satisfied);
                                chat::render_messages(ui, state, &object.id);
                            });
                    });
            });
            chat::render_composer(ui, state, object);
            style::right_border(ui, ui.max_rect());
        });
}

fn render_header(ui: &mut Ui, state: &mut SidebarState, object: &ObjectGeom) {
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
            let settings_rect = Rect::from_min_size(
                egui::pos2(rect.right() - 26.0, rect.top()),
                Vec2::splat(26.0),
            );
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
            if settings.clicked() {
                state.tree_visible = !state.tree_visible;
            }
            settings
                .on_hover_text("Настройки процесса")
                .on_hover_cursor(CursorIcon::PointingHand);

            style::paint_icon(
                ui,
                Rect::from_center_size(
                    egui::pos2(rect.left() + 8.0, rect.center().y),
                    Vec2::splat(16.0),
                ),
                "book-up",
                style::TEXT_SECONDARY,
            );
            let code = format!("#{}", object.id);
            let code_width = ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(code.clone(), style::mono(11.0), style::TEXT_DIM)
                    .size()
                    .x
            });
            let name_rect = Rect::from_min_max(
                egui::pos2(rect.left() + 24.0, rect.top()),
                egui::pos2(
                    (settings_rect.left() - 10.0 - code_width - 8.0).max(rect.left() + 24.0),
                    rect.bottom(),
                ),
            );
            text::paint_single_line(
                ui,
                name_rect,
                &object.name,
                style::semibold(14.0),
                style::TEXT,
            );
            text::paint_single_line_right(
                ui,
                Rect::from_min_max(
                    egui::pos2(settings_rect.left() - 10.0 - code_width, rect.top()),
                    egui::pos2(settings_rect.left() - 10.0, rect.bottom()),
                ),
                code,
                style::mono(11.0),
                style::TEXT_DIM,
            );
        });
    style::bottom_border(ui, header.response.rect);
}

fn render_description(ui: &mut Ui, state: &mut SidebarState, object: &ObjectGeom) {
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
                if state.editing_description {
                    style::GREEN
                } else if edit.hovered() {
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
                state.begin_description_edit(&object.id);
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
                let description = state.descriptions.get(&object.id);
                let (value, color) = match description {
                    Some(value) => (value.as_str(), style::TEXT_SECONDARY),
                    None => ("Добавьте краткое описание Процесса.", style::TEXT_DIM),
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
                state.save_description(&object.id);
            }
        });
    style::bottom_border(ui, section.response.rect);
}

fn render_chat_header(ui: &mut Ui, object: &ObjectGeom) {
    Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 10,
            right: 16,
            bottom: 8,
        })
        .show(ui, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
            text::paint_single_line(
                ui,
                rect,
                "ЧАТ С АГЕНТОМ",
                style::semibold(11.0),
                style::TEXT_DIM,
            );
            text::paint_single_line_right(
                ui,
                rect,
                format!("Агент #{}", object.id),
                style::mono(11.0),
                style::TEXT_DIM,
            );
        });
}

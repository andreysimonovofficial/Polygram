//! Описание узла.

use super::*;

pub(super) fn render_description(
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
                style::semibold(12.0),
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

            let placeholder = match target.kind {
                SidebarTargetKind::Department | SidebarTargetKind::Process => {
                    "Инструкция агенту: за что отвечает, как работает, что считать готовым, чего не делать"
                }
                SidebarTargetKind::Poly => "Добавьте краткое описание Поли.",
                SidebarTargetKind::User => "",
            };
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
                        let room = (ui.ctx().viewport_rect().height() * 0.4).max(90.0);
                        egui::ScrollArea::vertical().id_salt("description").max_height(room).show(ui, |ui| {
                            ui.add(
                                crate::app::controls::bare_area(&mut state.description_input)
                                    .font(style::regular(12.0))
                                    .text_color(style::AGENT_TEXT)
                                    .hint_text(RichText::new(placeholder).font(style::regular(12.0)))
                                    .desired_rows(5),
                            )
                        }).inner
                    });
                let response = edit_frame.inner;
                save |= response.has_focus()
                    && ui.input(|input| input.key_pressed(Key::Enter) && input.modifiers.command);
            } else {
                let (value, color) = if target.description.is_empty() {
                    (placeholder, style::TEXT_DIM)
                } else {
                    (target.description.as_str(), style::TEXT_SECONDARY)
                };
                // Длинная инструкция не вытесняет чат: целиком она видна при правке.
                let format = egui::TextFormat { font_id: style::regular(12.0), line_height: Some(18.125), color, ..Default::default() };
                let mut job = egui::text::LayoutJob::single_section(value.to_owned(), format);
                job.wrap = egui::text::TextWrapping { max_width: ui.available_width(), max_rows: 4, ..Default::default() };
                let galley = ui.painter().layout_job(job);
                ui.add(Label::new(galley));
            }
            if save {
                saved = Some((target.id.clone(), state.save_description()));
            }
        });
    style::bottom_border(ui, section.response.rect);
    saved
}

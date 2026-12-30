//! Шапка Совещания: тема, участники и ведущий.

use super::*;

pub(super) fn render_top(
    ui: &mut Ui,
    state: &mut SidebarState,
    view: &View,
    pressed: &mut Pressed,
) {
    let top = Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 14,
            right: 16,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            let buttons = view.call.is_none();
            // В звонке с одним собеседником выбирать участников незачем.
            let group = !view.meeting.is_direct();
            let members = format!("Участники: {}", view.meeting.members.len());
            let wide = ui.available_width() > WIDE;
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
            let tree = if state.tree_hidden {
                ("panel-left-open", "Показать боковую панель")
            } else {
                ("panel-left-close", "Скрыть")
            };
            let (tree_width, toggled) = header_button(ui, rect.left_top(), tree.0, tree.1, false);
            state.tree_hidden ^= toggled;
            let full = if state.full {
                ("minimize-2", "Вернуть карту")
            } else {
                ("maximize-2", "На весь экран")
            };
            let mut right = rect.right() - 32.0;
            if header_button(ui, egui::pos2(right, rect.top()), full.0, full.1, false).1 {
                state.full = !state.full;
                state.pinned = true;
            }
            if buttons {
                let archive = if view.meeting.archived {
                    ("archive-restore", "Вернуть из архива")
                } else {
                    ("archive", "В архив")
                };
                right -= 32.0;
                if header_button(
                    ui,
                    egui::pos2(right, rect.top()),
                    "trash",
                    "Удалить совещание",
                    false,
                )
                .1
                {
                    state.confirm_meeting_delete = Some(view.meeting.id.clone());
                }
                right -= 32.0;
                pressed.archive = header_button(
                    ui,
                    egui::pos2(right, rect.top()),
                    archive.0,
                    archive.1,
                    false,
                )
                .1;
            }
            if buttons && group && wide {
                let area = Rect::from_min_max(
                    egui::pos2(right - 180.0, rect.top()),
                    egui::pos2(right - 8.0, rect.bottom()),
                );
                let mut row = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(area)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                pressed.members =
                    controls::button(&mut row, Some(Lucide::UserPlus), &members).clicked();
                right = row.min_rect().left();
            }
            let icon = Rect::from_center_size(
                egui::pos2(rect.left() + tree_width + 16.0, rect.center().y),
                Vec2::splat(16.0),
            );
            style::paint_icon(ui, icon, "users", style::TEXT_SECONDARY);
            let title = Rect::from_min_max(
                egui::pos2(icon.right() + 8.0, rect.top()),
                egui::pos2(right - 10.0, rect.bottom()),
            );
            text::paint_single_line(
                ui,
                title,
                &view.meeting.topic,
                style::semibold(14.0),
                style::TEXT,
            );
            if !buttons {
                return;
            }
            if !wide && group {
                pressed.members = controls::button(ui, Some(Lucide::UserPlus), &members).clicked();
            }
            if state.confirm_meeting_delete.as_ref() == Some(&view.meeting.id) {
                ui.horizontal_wrapped(|ui| {
                    note(ui, "Удалить совещание со всеми сообщениями?");
                    pressed.delete =
                        controls::button(ui, Some(Lucide::Trash), "Точно удалить").clicked();
                    if controls::button(ui, None, "Оставить").clicked() {
                        state.confirm_meeting_delete = None;
                    }
                });
            }
            if !group {
                return;
            }
            let (speaker, next) = (view.speaker(), view.next());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                for person in &view.people {
                    let id = Some(person.id.as_str());
                    let role = if speaker == id {
                        "говорит"
                    } else if next == id {
                        "следующий"
                    } else if view.meeting.chair == person.id {
                        "ведёт"
                    } else if view.meeting.waits_for(&person.id) {
                        "ждём ответа"
                    } else if !person.agent {
                        "человек"
                    } else {
                        ""
                    };
                    chip(ui, &person.name, role, speaker == id);
                }
            });
            if view.meeting.is_fresh() && view.meeting.members.len() > 1 {
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    note(ui, "Порядок ведёт");
                    let names: Vec<_> = view
                        .people
                        .iter()
                        .map(|person| (person.id.clone(), person.name.clone(), person.agent))
                        .collect();
                    let mut chair = view.meeting.chair.clone();
                    chair_choice(ui, &mut chair, &names, 220.0);
                    pressed.chair = Some(chair).filter(|chair| *chair != view.meeting.chair);
                });
            }
        });
    style::bottom_border(ui, top.response.rect);
}

pub(super) fn chip(ui: &mut Ui, name: &str, role: &str, on: bool) {
    let (fill, border, color, muted) = if on {
        (Color32::WHITE, Color32::WHITE, DARK, DARK_MUTED)
    } else {
        (
            style::INPUT_BG,
            style::BORDER,
            style::TEXT_SECONDARY,
            style::TEXT_MUTED,
        )
    };
    let mut job = egui::text::LayoutJob::default();
    let font = if on {
        style::semibold(12.0)
    } else {
        style::regular(12.0)
    };
    job.append(name, 0.0, egui::TextFormat::simple(font, color));
    if !role.is_empty() {
        job.append(
            role,
            5.0,
            egui::TextFormat::simple(style::regular(12.0), muted),
        );
    }
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let (rect, _) = ui.allocate_exact_size(galley.size() + Vec2::new(18.0, 9.0), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.min + Vec2::new(9.0, 4.5), galley, color);
}

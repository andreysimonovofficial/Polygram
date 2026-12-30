//! Разговор: реплики, итог и утверждение.

use super::*;

pub(super) fn render_talk(
    ui: &mut Ui,
    state: &mut SidebarState,
    view: &View,
    pressed: &mut Pressed,
) {
    let state_line = view.state_line();
    let extra = [
        state.reply_for.is_some(),
        state.outgoing_target.is_some(),
        view.call_error.is_some(),
        !view.voice.dictation_notice.is_empty(),
        state.dropped_node.is_some(),
    ];
    let extra = extra.into_iter().filter(|shown| *shown).count() as f32 * 32.0;
    let top = ui.cursor().top();
    // В узкой панели над кнопками стоит ещё строка с подписью.
    let promise = if ui.available_width() - 50.0 < WIDE {
        24.0
    } else {
        0.0
    };
    let below =
        composer::BASE_HEIGHT + extra + promise + if state_line.is_some() { 45.0 } else { 0.0 };
    let height = (ui.available_height() - below).max(0.0);
    ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
        ScrollArea::vertical()
            .id_salt(("meeting", &view.meeting.id))
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                column(ui, COLUMN, |ui| {
                    Frame::new()
                        .inner_margin(Margin {
                            left: 16,
                            top: 12,
                            right: 16,
                            bottom: 8,
                        })
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if !view.meeting.description.is_empty() {
                                note(ui, &view.meeting.description);
                                ui.add_space(8.0);
                            }
                            if view.meeting.messages.is_empty() {
                                note(ui, "Напишите вопрос, участники обсудят его здесь.");
                            }
                            for (index, line) in view.meeting.messages.iter().enumerate() {
                                render_line(ui, state, view, index, line, pressed);
                            }
                            if let Some((node, text, widgets)) = &view.question {
                                said(
                                    ui,
                                    state,
                                    view.name(node),
                                    node,
                                    text,
                                    widgets,
                                    false,
                                    pressed,
                                );
                            } else if let (Some(partial), Some(node)) =
                                (&view.partial, view.speaker())
                            {
                                said(
                                    ui,
                                    state,
                                    view.name(node),
                                    node,
                                    partial,
                                    &[],
                                    false,
                                    pressed,
                                );
                            }
                        });
                });
            });
    });
    take_dragged(ui, state, top, view);
    if let Some(line) = state_line {
        let bar = Frame::new()
            .inner_margin(Margin::symmetric(16, 8))
            .show(ui, |ui| {
                column(ui, COLUMN, |ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 28.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            if view.meeting.round.is_some() {
                                pressed.stop = plain_button(ui, "Остановить");
                            }
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 28.0),
                                Sense::hover(),
                            );
                            text::paint_single_line(
                                ui,
                                rect,
                                &line,
                                style::regular(12.0),
                                style::TEXT_SECONDARY,
                            );
                        },
                    );
                });
            });
        ui.painter().hline(
            bar.response.rect.x_range(),
            bar.response.rect.top(),
            Stroke::new(1.0, style::SECTION_BORDER),
        );
    }
    column(ui, COLUMN, |ui| render_composer(ui, state, view, pressed));
}

/// Отдел или Процесс перетащили из древа в разговор: дальше человек выбирает, что с ним сделать.
pub(super) fn take_dragged(ui: &mut Ui, state: &mut SidebarState, top: f32, view: &View) {
    let area = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.max_rect().bottom());
    let over = egui::DragAndDrop::has_payload_of_type::<Dragged>(ui.ctx())
        && ui.rect_contains_pointer(area);
    if !over {
        return;
    }
    ui.painter().rect_stroke(
        area.shrink(3.0),
        CornerRadius::same(8),
        Stroke::new(1.0, style::TEXT_SECONDARY),
        StrokeKind::Inside,
    );
    if ui.input(|input| input.pointer.any_released()) {
        if let Some(node) = egui::DragAndDrop::take_payload::<Dragged>(ui.ctx()) {
            // Участника добавлять незачем, его только упоминают.
            if view.meeting.members.contains(&node.id) {
                mention(ui, state, &view.meeting.id, &node);
            } else {
                state.dropped_node = Some((*node).clone());
            }
        }
    }
}

pub(super) fn mention(ui: &Ui, state: &mut SidebarState, meeting: &str, node: &Dragged) {
    composer::insert_text(
        ui.ctx(),
        state,
        meeting,
        &format!("«{}» #{} ", node.name, node.id),
    );
}

/// Реплика участника: имя, текст, вложения и кнопки.
pub(super) fn said(
    ui: &mut Ui,
    state: &mut SidebarState,
    title: &str,
    author: &str,
    value: &str,
    widgets: &[ChatWidget],
    summary: bool,
    pressed: &mut Pressed,
) {
    let user = author == USER_ROOT_ID;
    let layout = if user {
        Layout::right_to_left(Align::Min)
    } else {
        Layout::left_to_right(Align::Min)
    };
    ui.with_layout(layout, |ui| {
        ui.set_max_width(ui.available_width() * if summary { 1.0 } else { 0.86 });
        let frame = if summary {
            chat::bubble(true).stroke(Stroke::new(1.0, style::BORDER_FOCUS))
        } else {
            chat::bubble(user)
        };
        frame.show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                if summary {
                    ui.set_width(ui.available_width());
                }
                if !user || title.starts_with("Только для") {
                    ui.label(
                        RichText::new(title)
                            .font(style::medium(12.0))
                            .color(style::TEXT_MUTED),
                    );
                    ui.add_space(4.0);
                }
                let color = if user { style::TEXT } else { style::AGENT_TEXT };
                if let Some(link) =
                    markdown::render(ui, value, color, markdown::TEXT_SIZE, &mut |_, _| false)
                {
                    pressed.link = Some((link, author.to_owned()));
                }
                for (index, widget) in widgets.iter().enumerate() {
                    let id = format!("meeting:{author}:{}:{index}", value.len());
                    chat::render_widget(ui, state, author, &id, widget, &mut pressed.widgets);
                }
            });
        });
    });
}

/// Кто утвердил итог или кнопка, которой его утверждают.
pub(super) fn render_decision(ui: &mut Ui, view: &View, line: &Line, pressed: &mut Pressed) {
    ui.add_space(8.0);
    if !line.approved.is_empty() {
        ui.label(
            RichText::new(format!("Утверждено: {}", line.approved))
                .font(style::regular(12.0))
                .color(style::TEXT_MUTED),
        );
    } else if view
        .meeting
        .proposal()
        .is_some_and(|last| last.id == line.id)
    {
        if main_button(ui, "Утвердить", true) {
            pressed.approve = Some(line.id.clone());
        }
    }
}

pub(super) fn render_line(
    ui: &mut Ui,
    state: &mut SidebarState,
    view: &View,
    index: usize,
    line: &Line,
    pressed: &mut Pressed,
) {
    let user = line.author == USER_ROOT_ID;
    let top = ui.cursor().top();
    ui.push_id(&line.id, |ui| match line.kind {
        LineKind::Speech => {
            let to = view.name(&line.to);
            let title = if to.is_empty() {
                line.name.clone()
            } else {
                format!("Только для: {to}")
            };
            said(
                ui,
                state,
                &title,
                &line.author,
                &line.text,
                &line.widgets,
                false,
                pressed,
            );
        }
        LineKind::Summary => {
            said(
                ui,
                state,
                &format!("{}, итог", line.name),
                &line.author,
                &line.text,
                &line.widgets,
                true,
                pressed,
            );
            render_decision(ui, view, line, pressed);
        }
        LineKind::Failed => {
            let text = if line.text.is_empty() {
                "Не ответил"
            } else {
                &line.text
            };
            said(
                ui,
                state,
                &line.name,
                &line.author,
                text,
                &[],
                false,
                pressed,
            );
        }
        LineKind::Waiting => {
            said(
                ui,
                state,
                &line.name,
                &line.author,
                "Ждём ответа человека",
                &[],
                false,
                pressed,
            );
            let answered = view.meeting.messages[index + 1..]
                .iter()
                .any(|later| later.author == line.author);
            if !answered && state.reply_for.as_deref() != Some(&line.author) {
                ui.add_space(4.0);
                if controls::low_button(ui, "Вписать ответ") {
                    state.reply_for = Some(line.author.clone());
                    let input = composer::input_id(&view.meeting.id);
                    ui.memory_mut(|memory| memory.request_focus(input));
                }
            }
        }
    });
    let (meta, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
    if ui.rect_contains_pointer(Rect::from_min_max(egui::pos2(meta.left(), top), meta.max))
        && line.kind != LineKind::Waiting
    {
        let layout = if user {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(meta).layout(layout));
        row.label(
            RichText::new(chat::short_time(&line.time))
                .font(style::mono(12.0))
                .color(style::TEXT_DIM),
        )
        .on_hover_text(&line.time);
        if chat::meta_icon(&mut row, egui_lucide::Lucide::Copy, "Скопировать сообщение").clicked()
        {
            row.ctx().copy_text(line.text.clone());
        }
    }
}

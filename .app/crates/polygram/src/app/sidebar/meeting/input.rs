//! Поле сообщения Совещания.

use super::*;

pub(super) fn render_composer(
    ui: &mut Ui,
    state: &mut SidebarState,
    view: &View,
    pressed: &mut Pressed,
) {
    let input_id = composer::input_id(&view.meeting.id);
    // Участника могли убрать, пока сообщение набирали.
    state.outgoing_target = state
        .outgoing_target
        .take()
        .filter(|id| view.agents.iter().any(|agent| agent.id == *id));
    state.reply_for = state
        .reply_for
        .take()
        .filter(|id| !view.name(id).is_empty());
    let answering = state.reply_for.is_some();
    let key_moved = !answering && composer::handle_mention_keys(ui, state, input_id, &view.agents);
    Frame::new()
        .inner_margin(Margin {
            left: 14,
            top: 10,
            right: 14,
            bottom: 24,
        })
        .show(ui, |ui| {
            let frame = Frame::new()
                .fill(style::INPUT_BG)
                .stroke(Stroke::new(1.0, style::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8));
            let shown = frame.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                if let Some(person) = state.reply_for.clone() {
                    if composer::extra_row(
                        ui,
                        &format!("Ответ от имени: {}", view.name(&person)),
                        "Отмена",
                    ) {
                        state.reply_for = None;
                    }
                }
                if let Some(to) = state.outgoing_target.clone() {
                    if composer::extra_row(ui, &format!("Кому: {}", view.name(&to)), "Отмена")
                    {
                        state.outgoing_target = None;
                    }
                }
                if let Some(node) = state.dropped_node.clone() {
                    ui.horizontal(|ui| {
                        if controls::low_button(ui, "Добавить в участники") {
                            pressed.invite = Some(node.id.clone());
                            state.dropped_node = None;
                        }
                        if controls::low_button(ui, "Упомянуть") {
                            state.dropped_node = None;
                            mention(ui, state, &view.meeting.id, &node);
                        }
                        if controls::low_button(ui, "Отмена") {
                            state.dropped_node = None;
                        }
                        ui.add(
                            Label::new(
                                RichText::new(&node.name)
                                    .font(style::regular(12.0))
                                    .color(style::TEXT_MUTED),
                            )
                            .truncate(),
                        );
                    });
                }
                if let Some(error) = &view.call_error {
                    pressed.close_error = composer::extra_row(ui, error, "Закрыть");
                }
                if !view.voice.dictation_notice.is_empty() {
                    pressed.close_notice =
                        composer::extra_row(ui, &view.voice.dictation_notice, "Закрыть");
                }
                let listening = view.voice.dictation == crate::app::voice::DictationStep::Listening;
                let input = composer::message_field(
                    ui,
                    &mut state.composer,
                    input_id,
                    if listening {
                        "Говорите…"
                    } else {
                        "Сообщение"
                    },
                );
                if input.changed() {
                    state.mention_index = 0;
                }
                pressed.send = input.has_focus()
                    && ui.input(|event| event.key_pressed(Key::Enter) && !event.modifiers.shift);
                let promise = if answering {
                    "Участники услышат этот ответ".to_owned()
                } else {
                    view.promise(state.outgoing_target.as_deref())
                };
                // Рядом с кнопками подпись не помещается в узкую панель целиком.
                let above = ui.available_width() < WIDE;
                if above {
                    let (rect, response) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
                    text::paint_single_line(
                        ui,
                        rect,
                        &promise,
                        style::regular(12.0),
                        style::TEXT_MUTED,
                    );
                    response.on_hover_text(&promise);
                }
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), controls::HEIGHT),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        pressed.send |=
                            controls::main_icon(ui, Lucide::SendHorizontal, "Отправить").clicked();
                        pressed.dictate = composer::dictation_button(ui, &view.voice);
                        pressed.ring = controls::icon(ui, Lucide::Phone, "Звонок").clicked();
                        if above {
                            return;
                        }
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), controls::HEIGHT),
                            Sense::hover(),
                        );
                        text::paint_single_line(
                            ui,
                            rect,
                            &promise,
                            style::regular(12.0),
                            style::TEXT_MUTED,
                        );
                        response.on_hover_text(promise);
                    },
                );
                input
            });
            if shown.inner.has_focus() {
                let stroke = Stroke::new(1.0, style::BORDER_FOCUS);
                ui.painter().rect_stroke(
                    shown.response.rect,
                    CornerRadius::same(8),
                    stroke,
                    StrokeKind::Inside,
                );
            }
            if !answering {
                composer::show_mention_menu(
                    ui,
                    state,
                    input_id,
                    &view.agents,
                    shown.response.rect,
                    key_moved,
                );
            }
        });
}

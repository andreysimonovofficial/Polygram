//! Экран звонка.

use super::*;

pub(super) fn render_call(ui: &mut Ui, view: &View, pressed: &mut Pressed) {
    let Some(call) = &view.call else { return };
    let height = (ui.available_height() - 61.0).max(0.0);
    ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
        ScrollArea::vertical()
            .id_salt("meeting_call")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                column(ui, COLUMN, |ui| {
                    Frame::new()
                        .inner_margin(Margin::symmetric(16, 8))
                        .show(ui, |ui| {
                            for person in &view.people {
                                let on = call.speaker.as_deref() == Some(&person.id);
                                let row = ui
                                    .scope(|ui| voice_row(ui, person, on.then_some(call)))
                                    .response
                                    .rect;
                                ui.painter().hline(
                                    row.x_range(),
                                    row.bottom() + 1.0,
                                    Stroke::new(1.0, style::SECTION_BORDER),
                                );
                            }
                        });
                });
            });
    });
    let bar = Frame::new()
        .inner_margin(Margin::symmetric(16, 16))
        .show(ui, |ui| {
            column(ui, COLUMN, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    pressed.mute = plain_button(
                        ui,
                        if call.muted {
                            "Включить микрофон"
                        } else {
                            "Выключить микрофон"
                        },
                    );
                    pressed.hang_up = plain_button(ui, "Завершить");
                    let state = match call {
                        CallView { ready: false, .. } => "Соединяю…",
                        CallView { muted: true, .. } => "Микрофон выключен",
                        CallView { hearing: true, .. } => "Слушаю Вас",
                        CallView { speaker: None, .. } if view.meeting.round.is_some() => "Думают…",
                        CallView { speaker: None, .. } => "Говори",
                        _ => "",
                    };
                    note(ui, state);
                });
            });
        });
    ui.painter().hline(
        bar.response.rect.x_range(),
        bar.response.rect.top(),
        Stroke::new(1.0, style::SECTION_BORDER),
    );
}

/// Строка звонка: громкость, имя, голос и слова говорящего.
pub(super) fn voice_row(ui: &mut Ui, person: &Person, call: Option<&CallView>) {
    ui.add_space(12.0);
    let on = call.is_some();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
    let level = call.map_or(0.0, |call| call.level.clamp(0.0, 1.0));
    for (index, share) in [0.7, 1.0, 0.8].into_iter().enumerate() {
        let height = 5.0 + 19.0 * level * share;
        let center = egui::pos2(rect.left() + 4.0 + index as f32 * 7.0, rect.center().y);
        let bar = Rect::from_center_size(center, Vec2::new(4.0, height));
        ui.painter().rect_filled(
            bar,
            CornerRadius::same(2),
            if on {
                Color32::WHITE
            } else {
                style::BORDER_FOCUS
            },
        );
    }
    let voice = if person.agent {
        person.voice
    } else {
        "человек, ответит текстом"
    };
    let width = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(voice.to_owned(), style::regular(12.0), style::TEXT)
            .size()
            .x
    });
    let middle = (rect.right() - width - 8.0).max(rect.left() + 34.0);
    let name = Rect::from_min_max(
        egui::pos2(rect.left() + 34.0, rect.top()),
        egui::pos2(middle, rect.bottom()),
    );
    let (font, color) = if on {
        (style::semibold(14.0), style::TEXT)
    } else {
        (style::medium(14.0), style::TEXT_SECONDARY)
    };
    text::paint_single_line(ui, name, &person.name, font, color);
    text::paint_single_line_right(
        ui,
        rect.with_min_x(middle),
        voice,
        style::regular(12.0),
        style::TEXT_MUTED,
    );
    if let Some(call) = call.filter(|call| !call.text.is_empty()) {
        ui.horizontal(|ui| {
            ui.add_space(34.0);
            ui.add(
                Label::new(
                    RichText::new(&call.text)
                        .font(style::regular(12.0))
                        .color(style::TEXT),
                )
                .wrap(),
            );
        });
    }
    ui.add_space(8.0);
}

//! Карточки в сообщениях: файлы, картинки, кнопки.

use super::*;

pub(super) fn widget_instance_id(
    target_id: &str,
    event_id: Option<&str>,
    message_index: usize,
    widget_index: usize,
) -> String {
    format!(
        "chat-widget:{target_id}:{}:{message_index}:{widget_index}",
        event_id.unwrap_or("no-event")
    )
}

pub(in super::super) fn render_widget(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    instance_id: &str,
    widget: &ChatWidget,
    actions: &mut Vec<ChatAction>,
) {
    ui.push_id(instance_id, |ui| {
        render_widget_content(ui, state, target_id, instance_id, widget, actions);
    });
}

pub(super) fn render_widget_content(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    instance_id: &str,
    widget: &ChatWidget,
    actions: &mut Vec<ChatAction>,
) {
    match widget {
        ChatWidget::Status { text } => {
            ui.add_space(4.0);
            let wrapped = wrap_text_to_width(ui, text, style::medium(12.0), ui.available_width());
            ui.label(
                RichText::new(wrapped)
                    .font(style::medium(12.0))
                    .color(style::TEXT_DIM),
            );
        }
        ChatWidget::Image { title, path, alt } => {
            ui.add_space(8.0);
            if !title.is_empty() {
                ui.label(
                    RichText::new(title)
                        .font(style::medium(12.0))
                        .color(style::TEXT),
                );
            }
            let response = render_cached_image(ui, state, path, instance_id, alt, 280.0);
            if response.clicked() {
                actions.push(ChatAction {
                    id: format!("open:{path}"),
                    label: "Открыть".to_owned(),
                    kind: ChatActionKind::OpenPath { path: path.clone() },
                });
            }
        }
        ChatWidget::Comparison {
            title,
            before_path,
            after_path,
        } => {
            ui.add_space(8.0);
            ui.label(
                RichText::new(title)
                    .font(style::medium(12.0))
                    .color(style::TEXT),
            );
            for (label, path) in [("До", before_path), ("После", after_path)] {
                ui.label(
                    RichText::new(label)
                        .font(style::regular(12.0))
                        .color(style::TEXT_DIM),
                );
                let response = render_cached_image(
                    ui,
                    state,
                    path,
                    &format!("{instance_id}:{label}"),
                    label,
                    190.0,
                );
                if response.clicked() {
                    actions.push(ChatAction {
                        id: format!("open:{path}"),
                        label: "Открыть".to_owned(),
                        kind: ChatActionKind::OpenPath { path: path.clone() },
                    });
                }
            }
        }
        ChatWidget::File {
            title,
            path,
            open_label,
        } => {
            render_file(ui, title, path, open_label, actions);
        }
        ChatWidget::Note {
            id,
            title,
            text,
            quote,
        } => {
            ui.add_space(8.0);
            let label = if *quote {
                format!("Цитата из заметки «{title}»")
            } else {
                format!("Заметка «{title}»")
            };
            if chat_action_button(ui, &label).clicked() {
                actions.push(ChatAction {
                    id: format!("note:{id}"),
                    label,
                    kind: ChatActionKind::OpenNote {
                        note_id: id.clone(),
                    },
                });
            }
            if *quote {
                ui.add(
                    egui::Label::new(
                        RichText::new(text)
                            .font(style::regular(12.0))
                            .color(style::TEXT_MUTED),
                    )
                    .wrap(),
                );
            }
        }
        ChatWidget::Secret {
            title,
            provider,
            configured,
        } => {
            ui.add_space(8.0);
            ui.label(
                RichText::new(title)
                    .font(style::medium(12.0))
                    .color(style::TEXT),
            );
            let input_id = format!("secret:{target_id}:{provider}");
            let input = state.secret_inputs.entry(input_id.clone()).or_default();
            ui.add(
                crate::app::controls::field(input)
                    .password(true)
                    .hint_text(if *configured {
                        "••••••••••••"
                    } else {
                        "Введите новый секрет"
                    })
                    .desired_width(ui.available_width()),
            );
            let label = if *configured {
                "Заменить ключ"
            } else {
                "Сохранить ключ"
            };
            if chat_action_button(ui, label).clicked() {
                actions.push(ChatAction {
                    id: input_id,
                    label: label.to_owned(),
                    kind: ChatActionKind::SaveSecret {
                        target_id: target_id.to_owned(),
                        provider: provider.clone(),
                    },
                });
            }
        }
        ChatWidget::Change(change) => guide::chips::render_change(
            ui,
            change,
            state.stale_changes.contains(&change.id),
            actions,
        ),
        ChatWidget::Actions {
            actions: widget_actions,
        } => {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                // Разрешения шире одного шага спрятаны в список у «Разрешить».
                let wider = |action: &&ChatAction| {
                    matches!(&action.kind, ChatActionKind::AnswerStep { allow: true, grant, .. } if *grant != Grant::Once)
                };
                let more: Vec<_> = widget_actions.iter().filter(wider).collect();
                for action in widget_actions.iter().filter(|action| !wider(action)) {
                    if chat_action_button(ui, &action.label).clicked() {
                        actions.push(action.clone());
                    }
                    if !more.is_empty() && matches!(action.kind, ChatActionKind::AnswerStep { allow: true, .. }) {
                        controls::menu(ui, None, RichText::new("Ещё").font(style::medium(12.0)), false, |ui| {
                            ui.set_width(300.0);
                            for action in &more {
                                if controls::menu_item(ui, None, &action.label, false) {
                                    actions.push((*action).clone());
                                }
                            }
                        });
                    }
                }
            });
        }
    }
}

pub(super) fn is_guide_reply(widget: &ChatWidget) -> bool {
    matches!(widget, ChatWidget::Actions { actions } if actions.iter().any(|action| matches!(action.kind, ChatActionKind::Guide(_))))
}

/// Файл одной строкой; полный путь виден при наведении на название.
pub(super) fn render_file(
    ui: &mut Ui,
    title: &str,
    path: &str,
    open_label: &str,
    actions: &mut Vec<ChatAction>,
) {
    ui.add_space(8.0);
    let size = Vec2::new(ui.available_width(), 26.0);
    let row = ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        if controls::low_button(ui, open_label) {
            actions.push(ChatAction {
                id: format!("open:{path}"),
                label: open_label.to_owned(),
                kind: ChatActionKind::OpenPath {
                    path: path.to_owned(),
                },
            });
        }
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width().max(0.0), 26.0),
            Sense::hover(),
        );
        text::paint_single_line(ui, rect, title, style::medium(12.0), style::TEXT);
        response.on_hover_text(path);
    });
    let preview = text_preview(ui, path);
    if !preview.is_empty() {
        ui.add(
            Label::new(
                RichText::new(preview)
                    .font(style::regular(12.0))
                    .color(style::TEXT_MUTED),
            )
            .wrap(),
        );
    }
    ui.painter().line_segment(
        [row.response.rect.left_top(), row.response.rect.right_top()],
        Stroke::new(1.0, style::CHIP_BORDER),
    );
}

/// Начало текстового файла. Читается один раз, пока файл не изменился.
pub(super) fn text_preview(ui: &Ui, path: &str) -> String {
    const SHOWN: usize = 160;
    let file = std::path::Path::new(path);
    let text = file.extension().is_some_and(|kind| {
        ["txt", "md", "csv"]
            .iter()
            .any(|text| kind.eq_ignore_ascii_case(text))
    });
    let changed = text
        .then(|| {
            std::fs::metadata(file)
                .and_then(|data| data.modified())
                .ok()
        })
        .flatten();
    let Some(changed) = changed else {
        return String::new();
    };
    let id = egui::Id::new(("file_preview", path, changed));
    if let Some(known) = ui.data(|data| data.get_temp::<String>(id)) {
        return known;
    }
    let mut start = Vec::new();
    if let Ok(file) = std::fs::File::open(file) {
        let _ = std::io::Read::read_to_end(&mut std::io::Read::take(file, 2048), &mut start);
    }
    let words = String::from_utf8_lossy(&start)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut preview: String = words
        .trim_start_matches('\u{feff}')
        .chars()
        .take(SHOWN)
        .collect();
    if words.chars().count() > SHOWN {
        preview.push('…');
    }
    ui.data_mut(|data| data.insert_temp(id, preview.clone()));
    preview
}

pub(super) fn chat_action_button(ui: &mut Ui, label: &str) -> egui::Response {
    controls::plain(ui, label)
}

pub(super) fn render_cached_image(
    ui: &mut Ui,
    state: &mut SidebarState,
    path: &str,
    instance_id: &str,
    alt: &str,
    max_height: f32,
) -> egui::Response {
    match state.image_cache.load(ui.ctx(), path, instance_id) {
        Ok((texture, size)) => ui
            .add(
                egui::Image::new((texture.id(), size))
                    .max_width(ui.available_width())
                    .max_height(max_height)
                    .corner_radius(4.0),
            )
            .on_hover_text(alt),
        Err(error) => {
            let wrapped =
                wrap_text_to_width(ui, &error, style::regular(12.0), ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(wrapped)
                        .font(style::regular(12.0))
                        .color(style::LIVE_RED),
                )
                .wrap(),
            )
            .on_hover_text(path)
        }
    }
}

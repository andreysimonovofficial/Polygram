//! Шапка узла: название, вкладки и автопилот.

use super::*;

/// Вкладки узла: у «Я» нет чата, у Поли — своих заметок.
pub(super) fn tabs(target: &SidebarTarget) -> &'static [Tab] {
    match target.kind {
        SidebarTargetKind::User => &[Tab::Notes],
        SidebarTargetKind::Poly => &[Tab::Chat],
        SidebarTargetKind::Department | SidebarTargetKind::Process => &[Tab::Chat, Tab::Notes],
    }
}

pub(super) fn render_tabs(ui: &mut Ui, state: &mut SidebarState, target: &SidebarTarget) {
    let tabs = tabs(target);
    if !tabs.contains(&state.tab) {
        state.tab = tabs[0];
    }
    // Одну вкладку выбирать не из чего.
    if tabs.len() == 1 {
        return;
    }
    let shown = state.tab;
    let row = Frame::new()
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for tab in tabs {
                    let text = match tab {
                        Tab::Chat => "Чат",
                        Tab::Notes => "Заметки",
                    };
                    let picked = *tab == shown;
                    let color = if picked {
                        style::TEXT
                    } else {
                        style::TEXT_MUTED
                    };
                    let label =
                        Label::new(RichText::new(text).font(style::medium(14.0)).color(color))
                            .sense(Sense::click())
                            .selectable(false);
                    let response = Frame::new()
                        .inner_margin(Margin::symmetric(8, 8))
                        .show(ui, |ui| ui.add(label))
                        .inner;
                    if picked {
                        let line = response.rect.expand2(Vec2::new(0.0, 9.0));
                        ui.painter().hline(
                            line.x_range(),
                            line.bottom(),
                            Stroke::new(2.0, style::TEXT),
                        );
                    }
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        state.tab = *tab;
                    }
                }
            });
        });
    style::bottom_border(ui, row.response.rect);
}

/// Автопилот виден в чате всегда: человек помнит о нём и выключает одним нажатием.
pub(super) fn render_autopilot(
    ui: &mut Ui,
    state: &SidebarState,
    target_id: &str,
) -> Option<ChatAction> {
    let link = state.node_config(target_id).claude;
    if !link.enabled || !link.autopilot {
        return None;
    }
    let mut off = false;
    Frame::new()
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let text = "Автопилот включён, разрешений не спрашивает";
                ui.label(
                    RichText::new(text)
                        .font(style::regular(12.0))
                        .color(style::TEXT_SECONDARY),
                );
                off = crate::app::controls::low_button(ui, "Выключить");
            });
        });
    off.then(|| ChatAction {
        id: format!("autopilot-off:{target_id}"),
        label: "Выключить".to_owned(),
        kind: ChatActionKind::AutopilotOff {
            target_id: target_id.to_owned(),
        },
    })
}

/// Высота шапки и её кнопок.
pub(in super::super) const HEADER: f32 = crate::app::controls::HEIGHT;

/// Шапка чата. У правого края по порядку: пауза, настройки, на весь экран. Возвращает нажатие паузы.
pub(super) fn render_header(
    ui: &mut Ui,
    state: &mut SidebarState,
    target: &SidebarTarget,
    paused: Option<bool>,
) -> bool {
    let mut pause = false;
    let header = Frame::new()
        .inner_margin(Margin {
            left: 16,
            top: 14,
            right: 16,
            bottom: 12,
        })
        .show(ui, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER), Sense::hover());
            let full_rect = Rect::from_min_size(
                egui::pos2(rect.right() - HEADER, rect.top()),
                Vec2::splat(HEADER),
            );
            let settings_rect = full_rect.translate(egui::vec2(-HEADER, 0.0));
            guide::mark(ui, &format!("gear:{}", target.id), settings_rect);
            if header_button(
                ui,
                settings_rect.min,
                "settings",
                target.settings_title(),
                false,
            )
            .1
            {
                state.open_settings(target.id.clone());
            }
            let tree = if state.tree_hidden {
                ("panel-left-open", "Показать боковую панель")
            } else {
                ("panel-left-close", "Скрыть")
            };
            let tree_width =
                header_button(ui, rect.left_top(), tree.0, tree.1, rect.width() > 520.0);
            if tree_width.1 {
                state.tree_hidden = !state.tree_hidden;
            }
            let rect = rect.with_min_x(rect.left() + tree_width.0 + 8.0);
            crate::app::icons::paint_lucide_image(
                ui,
                Rect::from_center_size(
                    egui::pos2(rect.left() + 8.0, rect.center().y),
                    Vec2::splat(16.0),
                ),
                target.icon,
                style::TEXT_SECONDARY,
            );
            let full = if state.full {
                ("minimize-2", "Вернуть карту")
            } else {
                ("maximize-2", "На весь экран")
            };
            if header_button(ui, full_rect.min, full.0, full.1, false).1 {
                state.full = !state.full;
                // После возврата карты панель остаётся на виду.
                state.pinned = true;
            }
            let mut buttons_left = settings_rect.left();
            // Паузу держат Отделы и Процессы: у Поли и «Я» своей работы по Запросу нет.
            let works = matches!(
                target.kind,
                SidebarTargetKind::Department | SidebarTargetKind::Process
            );
            if let Some(paused) = paused.filter(|_| works) {
                buttons_left -= HEADER;
                let (icon, hint) = if paused {
                    ("play", "Продолжить работу")
                } else {
                    ("pause", "Пауза")
                };
                pause =
                    header_button(ui, egui::pos2(buttons_left, rect.top()), icon, hint, false).1;
            }
            let code = target.code();
            let code_width = code.as_ref().map_or(0.0, |code| {
                ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(code.clone(), style::mono(12.0), style::TEXT_DIM)
                        .size()
                        .x
                })
            });
            let code_gap = if code.is_some() { 8.0 } else { 0.0 };
            let name_rect = Rect::from_min_max(
                egui::pos2(rect.left() + 24.0, rect.top()),
                egui::pos2(
                    (buttons_left - 10.0 - code_width - code_gap).max(rect.left() + 24.0),
                    rect.bottom(),
                ),
            );
            text::paint_single_line(
                ui,
                name_rect,
                &target.name,
                style::semibold(14.0),
                style::TEXT,
            );
            if let Some(code) = code {
                text::paint_single_line_right(
                    ui,
                    Rect::from_min_max(
                        egui::pos2(buttons_left - 10.0 - code_width, rect.top()),
                        egui::pos2(buttons_left - 10.0, rect.bottom()),
                    ),
                    code,
                    style::mono(12.0),
                    style::TEXT_DIM,
                );
            }
        });
    style::bottom_border(ui, header.response.rect);
    pause
}

/// Кнопка шапки: иконка и, если есть место, подпись. Возвращает ширину и нажатие.
pub(in super::super) fn header_button(
    ui: &mut Ui,
    at: egui::Pos2,
    icon: &str,
    hint: &str,
    labelled: bool,
) -> (f32, bool) {
    let area = Rect::from_min_size(at, Vec2::new(ui.max_rect().right() - at.x, HEADER));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("header", hint))
            .max_rect(area)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let icon = style::icon(icon);
    let response = if labelled {
        crate::app::controls::quiet(&mut child, Some(icon), hint)
    } else {
        crate::app::controls::icon(&mut child, icon, hint)
    };
    (response.rect.width(), response.clicked())
}

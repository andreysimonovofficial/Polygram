//! Выбор состава и темы.

use super::*;

pub(super) fn show_draft(app: &mut PolygramApp, ui: &mut Ui) {
    let Some(mut draft) = app.sidebar.meeting_draft.take() else {
        return;
    };
    let refusal = app.draft_refusal(&draft);
    let names: Vec<(String, String, bool)> = draft
        .members
        .iter()
        .filter_map(|id| Some((id.clone(), app.person_name(id)?, app.is_agent(id))))
        .collect();
    let nodes: Vec<SidebarTarget> = app
        .canvas
        .objects
        .iter()
        .filter_map(SidebarTarget::from_object)
        .collect();
    let mut answer = None;
    let title = if draft.id.is_some() {
        "Участники"
    } else {
        "Новое совещание"
    };
    panel(ui, &mut app.sidebar, |ui, _| {
        if controls::head(ui, title, "", None) {
            answer = Some(false);
        }
        // Кнопки стоят внизу и видны при любом числе участников.
        const FOOT: f32 = 57.0;
        let height = (ui.available_height() - FOOT).max(0.0);
        ScrollArea::vertical()
            .id_salt("meeting_draft")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                column(ui, COLUMN, |ui| {
                    Frame::new()
                        .inner_margin(Margin::symmetric(24, 8))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            note(ui, "Тема");
                            ui.add(
                                controls::field(&mut draft.topic)
                                    .hint_text("Например: бюджет на январь"),
                            );
                            ui.add_space(12.0);
                            note(ui, "Описание");
                            ui.add(
                                controls::area(&mut draft.description)
                                    .hint_text("Что обсудить и что должно получиться")
                                    .desired_rows(3),
                            );
                            ui.add_space(12.0);
                            note(
                                ui,
                                &format!(
                                    "Участники: {}. Отметьте их здесь или в древе.",
                                    names.len()
                                ),
                            );
                            choose_members(ui, &mut draft, &nodes);
                            ui.add_space(12.0);
                            note(ui, "Порядок ведёт");
                            let width = ui.available_width();
                            chair_choice(ui, &mut draft.chair, &names, width);
                            note(
                                ui,
                                "Даёт слово по очереди, останавливает спор и подводит итог.",
                            );
                            if let Some(refusal) = &refusal {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(refusal)
                                        .font(style::regular(14.0))
                                        .color(style::TEXT),
                                );
                            }
                        });
                });
            });
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.cursor().top(),
            Stroke::new(1.0, style::SECTION_BORDER),
        );
        Frame::new()
            .inner_margin(Margin::symmetric(24, 12))
            .show(ui, |ui| {
                let size = Vec2::new(ui.available_width(), controls::HEIGHT);
                ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = controls::GAP;
                    let label = if draft.id.is_some() {
                        "Сохранить"
                    } else {
                        "Начать"
                    };
                    if main_button(ui, label, !names.is_empty() && refusal.is_none()) {
                        answer = Some(true);
                    }
                    if plain_button(ui, "Отмена") {
                        answer = Some(false);
                    }
                });
            });
    });
    if answer != Some(false) {
        app.sidebar.meeting_draft = Some(draft);
    }
    if answer == Some(true) {
        app.save_draft();
    }
}

/// Список Отделов и Процессов с поиском: отмеченные всегда сверху.
pub(super) fn choose_members(ui: &mut Ui, draft: &mut Draft, nodes: &[SidebarTarget]) {
    controls::search(ui, &mut draft.search, "Найти по названию или номеру");
    let query = draft.search.trim().trim_start_matches('#').to_lowercase();
    let fits = |node: &&SidebarTarget| {
        node.name.to_lowercase().contains(&query) || node.id.starts_with(&query)
    };
    let (mut shown, rest): (Vec<_>, Vec<_>) = nodes
        .iter()
        .partition(|node| draft.members.contains(&node.id));
    shown.extend(rest.into_iter().filter(fits));
    ScrollArea::vertical()
        .id_salt("meeting_members")
        .max_height(220.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for node in shown {
                let mut on = draft.members.contains(&node.id);
                let label = RichText::new(format!("{}  #{}", node.name, node.id))
                    .font(style::regular(14.0));
                if controls::checkbox(ui, &mut on, label).changed() {
                    draft.members.retain(|id| *id != node.id);
                    if on {
                        draft.members.push(node.id.clone());
                    }
                }
            }
        });
}

pub(super) fn chair_choice(
    ui: &mut Ui,
    chair: &mut String,
    names: &[(String, String, bool)],
    width: f32,
) {
    const NOBODY: &str = "Никто, по одному ответу";
    let agents = names
        .iter()
        .filter(|(id, _, agent)| *agent && id != AGENT_ROOT_ID)
        .map(|(id, name, _)| (id.as_str(), name.as_str()));
    let choice: Vec<(&str, &str)> = [(AGENT_ROOT_ID, "Поли")]
        .into_iter()
        .chain(agents)
        .chain([("", NOBODY)])
        .collect();
    // Ведущего убрали из участников.
    if !choice.iter().any(|(id, _)| *id == chair.as_str()) {
        *chair = AGENT_ROOT_ID.to_owned();
    }
    let shown = choice
        .iter()
        .find(|(id, _)| *id == chair.as_str())
        .map_or(NOBODY, |(_, name)| name);
    controls::choice("meeting_chair")
        .width(width)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (id, name) in &choice {
                controls::option(ui, chair, (*id).to_owned(), *name);
            }
        });
}

use egui::{CornerRadius, Rect, Sense, Stroke, StrokeKind, Vec2};

use super::super::model::SourceConfig;
use super::source_name;
use super::Action;
use crate::app::{design, PolygramApp};

pub(super) fn render_source_list(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    sources: &[SourceConfig],
    actions: &mut Vec<Action>,
) {
    let theme = app.canvas.theme.clone();
    let search = app.sources.ui.view.search.to_lowercase();
    let visible: Vec<&SourceConfig> = sources
        .iter()
        .filter(|source| {
            search.is_empty()
                || source.name.to_lowercase().contains(&search)
                || source.metrics.iter().any(|metric| {
                    metric.name.to_lowercase().contains(&search)
                        || metric.path.to_lowercase().contains(&search)
                })
        })
        .collect();
    design::section_title(ui, &theme, "Подключения");
    ui.horizontal(|ui| {
        if design::secondary_button(ui, &theme, "Выбрать все").clicked() {
            app.sources.ui.selected_sources =
                visible.iter().map(|source| source.id.clone()).collect();
        }
        if design::secondary_button(ui, &theme, "Снять выбор").clicked() {
            app.sources.ui.selected_sources.clear();
        }
    });

    let selected: Vec<&SourceConfig> = sources
        .iter()
        .filter(|source| app.sources.ui.selected_sources.contains(&source.id))
        .collect();
    if !selected.is_empty() {
        design::muted(ui, &theme, format!("Выбрано: {}", selected.len()));
        let active_ids: Vec<String> = selected
            .iter()
            .filter(|source| !source.deleted)
            .map(|source| source.id.clone())
            .collect();
        let deleted_ids: Vec<String> = selected
            .iter()
            .filter(|source| source.deleted)
            .map(|source| source.id.clone())
            .collect();
        if !active_ids.is_empty()
            && design::secondary_button(ui, &theme, format!("Отключить ({})", active_ids.len()))
                .clicked()
        {
            actions.push(Action::DeleteMany(active_ids));
        }
        if !deleted_ids.is_empty() {
            if design::secondary_button(ui, &theme, format!("Восстановить ({})", deleted_ids.len()))
                .clicked()
            {
                actions.push(Action::RestoreMany(deleted_ids.clone()));
            }
            if design::secondary_button(
                ui,
                &theme,
                format!("Удалить навсегда ({})", deleted_ids.len()),
            )
            .clicked()
            {
                actions.push(Action::PermanentlyDelete(deleted_ids));
            }
        }
    }

    let mut drop_target = None;
    for source in visible {
        let selected = app.sources.ui.view.selected_source.as_ref() == Some(&source.id);
        let frame = design::panel_frame(&theme, selected).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let mut checked = app.sources.ui.selected_sources.contains(&source.id);
                if ui.checkbox(&mut checked, "").changed() {
                    if checked {
                        app.sources.ui.selected_sources.push(source.id.clone());
                    } else {
                        app.sources
                            .ui
                            .selected_sources
                            .retain(|id| id != &source.id);
                    }
                }
                source_icon_box(ui, &theme, source);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    design::section_title(ui, &theme, source_name(source));
                    ui.horizontal(|ui| {
                        design::status_dot(ui, source_status_color(app, source));
                        design::muted(ui, &theme, source_status_text(app, source));
                    });
                });
            });
        });
        let mut card_rect = frame.response.rect;
        card_rect.min.x += 34.0;
        let response = ui.interact(
            card_rect,
            egui::Id::new(("source_card", &source.id)),
            if search.is_empty() {
                Sense::click_and_drag()
            } else {
                Sense::click()
            },
        );
        if response.hovered() {
            ui.painter().rect_stroke(
                frame.response.rect,
                CornerRadius::same(6),
                Stroke::new(
                    1.0,
                    if selected {
                        theme.accent
                    } else {
                        theme.border_hover
                    },
                ),
                StrokeKind::Outside,
            );
        }
        if response.clicked() {
            actions.push(Action::SelectSource(source.id.clone()));
        }
        if search.is_empty() && response.drag_started() {
            app.sources.ui.dragging_source = Some(source.id.clone());
        }
        let pointer = ui.input(|input| input.pointer.interact_pos());
        if let (Some(dragging), Some(pointer)) = (app.sources.ui.dragging_source.as_ref(), pointer)
        {
            if dragging != &source.id && card_rect.contains(pointer) {
                drop_target = Some((
                    dragging.clone(),
                    source.id.clone(),
                    pointer.y >= card_rect.center().y,
                ));
            }
        }
        ui.add_space(8.0);
    }

    if ui.input(|input| input.pointer.any_released()) {
        if let Some((source_id, target_id, after)) = drop_target {
            actions.push(Action::ReorderSource {
                source_id,
                target_id,
                after,
            });
        }
        app.sources.ui.dragging_source = None;
    }

    if sources.is_empty() {
        design::empty_state(ui, &theme, "Пока нет подключений");
    } else if !search.is_empty()
        && !sources.iter().any(|source| {
            source.name.to_lowercase().contains(&search)
                || source.metrics.iter().any(|metric| {
                    metric.name.to_lowercase().contains(&search)
                        || metric.path.to_lowercase().contains(&search)
                })
        })
    {
        design::empty_state(ui, &theme, "Подключения не найдены");
    }
}

fn source_icon_box(ui: &mut egui::Ui, theme: &polygram_canvas::Theme, source: &SourceConfig) {
    let rect = Rect::from_center_size(ui.cursor().min + Vec2::splat(16.0), Vec2::splat(32.0));
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), theme.input_bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, theme.card_border),
        StrokeKind::Outside,
    );
    design::paint_icon(
        ui,
        rect.shrink(8.0),
        design::source_icon(&source.icon),
        theme.accent,
    );
    ui.advance_cursor_after_rect(rect);
}

fn source_status_text(app: &PolygramApp, source: &SourceConfig) -> String {
    if app.sources.is_in_flight(&source.id) {
        "Синхронизация…".to_owned()
    } else if source.deleted {
        "Отключён".to_owned()
    } else if source.last_error.is_some() {
        "Ошибка соединения".to_owned()
    } else if let Some(last) = source.last_sync {
        format!(
            "Обновлено {}",
            last.with_timezone(&chrono::Local).format("%H:%M:%S")
        )
    } else {
        "Ожидает подключения".to_owned()
    }
}

fn source_status_color(app: &PolygramApp, source: &SourceConfig) -> egui::Color32 {
    let theme = &app.canvas.theme;
    if app.sources.is_in_flight(&source.id) {
        theme.status_warning
    } else if source.deleted {
        theme.text_dim
    } else if source.last_error.is_some() {
        theme.status_deficit
    } else if source.last_sync.is_some() {
        theme.status_ok
    } else {
        theme.text_dim
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_update_time_uses_local_timezone() {
        let app = PolygramApp::new();
        let mut source = SourceConfig::new();
        source.last_sync = Some(
            chrono::DateTime::<chrono::Utc>::from_timestamp(0, 0).expect("valid Unix timestamp"),
        );
        let local_time = source
            .last_sync
            .expect("assigned synchronization time")
            .with_timezone(&chrono::Local)
            .format("%H:%M:%S");

        assert_eq!(
            source_status_text(&app, &source),
            format!("Обновлено {local_time}")
        );
    }
}

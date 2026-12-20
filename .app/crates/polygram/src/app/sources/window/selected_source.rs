use egui::{CornerRadius, Rect, Sense, Stroke, StrokeKind, Vec2};

use super::super::binding_targets::LocalTarget;
use super::super::model::SourceConfig;
use super::source_name;
use super::Action;
use crate::app::{design, PolygramApp};

pub(super) fn render_selected_source(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    source: &SourceConfig,
    local_targets: &[LocalTarget],
    actions: &mut Vec<Action>,
) {
    let theme = &app.canvas.theme;
    ui.horizontal(|ui| {
        design::section_title(ui, theme, source_name(source));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if source.deleted {
                if design::secondary_button(ui, theme, "Восстановить").clicked() {
                    actions.push(Action::Restore(source.id.clone()));
                }
                if design::icon_button(
                    ui,
                    theme,
                    egui_lucide::Lucide::Trash,
                    "Удалить безвозвратно",
                )
                .clicked()
                {
                    actions.push(Action::PermanentlyDelete(vec![source.id.clone()]));
                }
            } else {
                if design::icon_button(ui, theme, egui_lucide::Lucide::Trash, "Удалить источник")
                    .clicked()
                {
                    actions.push(Action::Delete(source.id.clone()));
                }
                if design::icon_button(ui, theme, egui_lucide::Lucide::Pencil, "Настроить источник")
                    .clicked()
                {
                    actions.push(Action::EditSource(source.id.clone()));
                }
            }
        });
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!source.deleted, egui::Button::new("Обновить всё"))
            .clicked()
        {
            actions.push(Action::Refresh(source.id.clone(), false));
        }
        if ui
            .add_enabled(!source.deleted, egui::Button::new("Получить список"))
            .clicked()
        {
            actions.push(Action::Refresh(source.id.clone(), true));
        }
        design::muted(ui, theme, format!("Показателей: {}", source.metrics.len()));
    });
    if let Some(error) = &source.last_error {
        ui.add_space(6.0);
        ui.colored_label(theme.status_deficit, error);
    }
    ui.add_space(12.0);

    if let Some(metric_id) = app.sources.ui.view.selected_metric.clone() {
        if let Some(metric) = source.metrics.iter().find(|metric| metric.id == metric_id) {
            super::super::metric_detail::render(ui, app, source, metric, local_targets, actions);
            return;
        }
    }

    let search = app.sources.ui.view.search.to_lowercase();
    for metric in source.metrics.iter().filter(|metric| {
        search.is_empty()
            || metric.name.to_lowercase().contains(&search)
            || metric.path.to_lowercase().contains(&search)
    }) {
        let frame = design::input_frame(theme, false, false).show(ui, |ui| {
            ui.horizontal(|ui| {
                design::paint_icon(
                    ui,
                    Rect::from_center_size(ui.cursor().min + Vec2::splat(7.0), Vec2::splat(14.0)),
                    design::metric_icon(&metric.icon),
                    theme.text_muted,
                );
                ui.add_space(18.0);
                design::label(ui, theme, &metric.name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if app.sources.ui.pending_binding.is_some()
                        && source.enabled
                        && !source.deleted
                        && design::secondary_button(ui, theme, "Привязать").clicked()
                    {
                        actions.push(Action::AddPendingBinding {
                            source_id: source.id.clone(),
                            metric_id: metric.id.clone(),
                        });
                    }
                    design::mono(ui, theme, format!("{} {}", metric.value, metric.unit));
                });
            });
        });
        let mut selection_rect = frame.response.rect;
        if app.sources.ui.pending_binding.is_some() && source.enabled && !source.deleted {
            selection_rect.max.x -= 100.0;
        }
        let response = ui.interact(
            selection_rect,
            egui::Id::new(("metric_row", &metric.id)),
            Sense::click(),
        );
        if response.hovered() {
            ui.painter().rect_stroke(
                frame.response.rect,
                CornerRadius::same(4),
                Stroke::new(1.0, theme.border_hover),
                StrokeKind::Outside,
            );
        }
        if response.clicked() {
            actions.push(Action::SelectMetric(metric.id.clone()));
        }
        response.on_hover_text(format!(
            "{} · привязок: {}",
            metric.path,
            metric.bindings.len()
        ));
        ui.add_space(5.0);
    }
    if source.metrics.is_empty() {
        design::empty_state(
            ui,
            theme,
            "Получите список показателей после настройки соединения",
        );
    }
}

//! Подробная настройка внешнего показателя и его привязок к карте.

use polygram_core::MetricKind;

use super::binding_targets::LocalTarget;
use super::model::{ExternalMetric, SourceConfig};
use super::window::Action;
use crate::app::{design, PolygramApp};

/// Отображает редактируемые свойства и привязки выбранного показателя.
pub(super) fn render(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    source: &SourceConfig,
    metric: &ExternalMetric,
    local_targets: &[LocalTarget],
    actions: &mut Vec<Action>,
) {
    let theme = app.canvas.theme;
    if design::secondary_button(ui, &theme, "← Все показатели").clicked() {
        actions.push(Action::ClearMetric);
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        design::section_title(ui, &theme, &metric.name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            design::mono(ui, &theme, format!("{} {}", metric.value, metric.unit));
        });
    });
    design::muted(ui, &theme, &metric.path);
    if let Some(updated) = metric.updated_at {
        design::muted(
            ui,
            &theme,
            format!(
                "Обновлено: {} · наблюдений: {}",
                updated.format("%d.%m.%Y %H:%M:%S UTC"),
                metric.history.len()
            ),
        );
    }
    ui.add_space(12.0);

    design::panel_frame(&theme, false).show(ui, |ui| {
        design::field_label(ui, &theme, "Название показателя");
        let mut name = metric.name.clone();
        if ui
            .add(egui::TextEdit::singleline(&mut name).desired_width(ui.available_width()))
            .changed()
        {
            update_metric(
                app,
                source,
                metric,
                name,
                metric.icon.clone(),
                metric.kind,
                metric.unit.clone(),
                metric.scale,
            );
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                design::field_label(ui, &theme, "Единица");
                let mut unit = metric.unit.clone();
                if ui
                    .add(egui::TextEdit::singleline(&mut unit).desired_width(110.0))
                    .changed()
                {
                    update_metric(
                        app,
                        source,
                        metric,
                        metric.name.clone(),
                        metric.icon.clone(),
                        metric.kind,
                        unit,
                        metric.scale,
                    );
                }
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                design::field_label(ui, &theme, "Множитель");
                let mut scale = metric.scale;
                if ui
                    .add(egui::DragValue::new(&mut scale).speed(0.01))
                    .changed()
                {
                    update_metric(
                        app,
                        source,
                        metric,
                        metric.name.clone(),
                        metric.icon.clone(),
                        metric.kind,
                        metric.unit.clone(),
                        scale,
                    );
                }
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            design::field_label(ui, &theme, "Иконка");
            let mut icon = metric.icon.clone();
            egui::ComboBox::from_id_salt("external_metric_icon")
                .selected_text(&icon)
                .show_ui(ui, |ui| {
                    for candidate in ["number", "money", "text", "date", "binary"] {
                        ui.selectable_value(&mut icon, candidate.to_owned(), candidate);
                    }
                });
            if icon != metric.icon {
                update_metric(
                    app,
                    source,
                    metric,
                    metric.name.clone(),
                    icon,
                    metric.kind,
                    metric.unit.clone(),
                    metric.scale,
                );
            }
            design::field_label(ui, &theme, "Тип");
            let mut kind = metric.kind;
            egui::ComboBox::from_id_salt("external_metric_kind")
                .selected_text(kind_label(kind))
                .show_ui(ui, |ui| {
                    for candidate in [
                        MetricKind::Number,
                        MetricKind::Money,
                        MetricKind::Percentage,
                        MetricKind::Duration,
                        MetricKind::Binary,
                        MetricKind::Text,
                        MetricKind::Date,
                        MetricKind::Deadline,
                    ] {
                        ui.selectable_value(&mut kind, candidate, kind_label(candidate));
                    }
                });
            if kind != metric.kind {
                update_metric(
                    app,
                    source,
                    metric,
                    metric.name.clone(),
                    metric.icon.clone(),
                    kind,
                    metric.unit.clone(),
                    metric.scale,
                );
            }
        });
    });
    ui.add_space(12.0);

    design::panel_frame(&theme, false).show(ui, |ui| {
        design::section_title(ui, &theme, "Привязки к Polygram");
        ui.add_space(8.0);
        for binding in &metric.bindings {
            design::input_frame(&theme, false, false).show(ui, |ui| {
                ui.horizontal(|ui| {
                    design::label(
                        ui,
                        &theme,
                        format!("{} / {}", binding.object, binding.entry),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if design::icon_button(ui, &theme, egui_lucide::Lucide::X, "Отвязать")
                            .clicked()
                        {
                            actions.push(Action::RemoveBinding {
                                source_id: source.id.clone(),
                                metric_id: metric.id.clone(),
                                binding: binding.clone(),
                            });
                        }
                    });
                });
            });
            ui.add_space(5.0);
        }
        if local_targets.is_empty() {
            design::muted(
                ui,
                &theme,
                "Сначала создайте показатель в Запросе или Результате Процесса",
            );
            return;
        }
        let selected = app.sources.ui.binding_selection.clone();
        egui::ComboBox::from_id_salt("binding_target")
            .selected_text(
                selected
                    .as_ref()
                    .and_then(|selected| {
                        local_targets
                            .iter()
                            .find(|target| target.binding == *selected)
                    })
                    .map(|target| target.label.clone())
                    .unwrap_or_else(|| "Выберите показатель Polygram".to_owned()),
            )
            .show_ui(ui, |ui| {
                for target in local_targets {
                    ui.selectable_value(
                        &mut app.sources.ui.binding_selection,
                        Some(target.binding.clone()),
                        &target.label,
                    );
                }
            });
        ui.add_space(8.0);
        if let Some(binding) = app.sources.ui.binding_selection.clone() {
            if design::primary_button(ui, &theme, "Добавить привязку").clicked() {
                actions.push(Action::AddBinding {
                    source_id: source.id.clone(),
                    metric_id: metric.id.clone(),
                    binding,
                });
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn update_metric(
    app: &mut PolygramApp,
    source: &SourceConfig,
    metric: &ExternalMetric,
    name: String,
    icon: String,
    kind: MetricKind,
    unit: String,
    scale: f64,
) {
    app.sources
        .registry_mut()
        .update_metric(&source.id, &metric.id, name, icon, kind, unit, scale);
}

fn kind_label(kind: MetricKind) -> &'static str {
    match kind {
        MetricKind::Number => "Число",
        MetricKind::Money => "Деньги",
        MetricKind::Percentage => "Процент",
        MetricKind::Duration => "Длительность",
        MetricKind::Binary => "Да / нет",
        MetricKind::Text => "Текст",
        MetricKind::Date => "Дата",
        MetricKind::Deadline => "Срок",
        _ => "Другой",
    }
}

use egui::{Rect, Vec2};

use super::super::binding_targets::LocalTarget;
use super::super::model::{ExternalMetric, MetricBinding, SourceConfig};
use super::source_name;
use super::Action;
use crate::app::{design, PolygramApp};

pub(super) fn render_binding_picker(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    sources: &[SourceConfig],
    targets: &[LocalTarget],
    binding: MetricBinding,
    actions: &mut Vec<Action>,
) {
    let theme = app.canvas.theme.clone();
    let target = targets.iter().find(|target| target.binding == binding);
    design::input_frame(&theme, true, false).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                if let Some(target) = target {
                    design::label(ui, &theme, format!("Привязка: {}", target.title));
                    design::muted(ui, &theme, &target.location);
                } else {
                    design::label(ui, &theme, "Привязка показателя");
                    design::muted(
                        ui,
                        &theme,
                        format!("#{} / #{}", binding.object, binding.entry),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if design::secondary_button(ui, &theme, "Отмена").clicked() {
                    actions.push(Action::CancelPendingBinding);
                }
            });
        });
    });
    ui.add_space(8.0);

    design::input_frame(&theme, false, false).show(ui, |ui| {
        ui.horizontal(|ui| {
            design::paint_icon(
                ui,
                Rect::from_center_size(ui.cursor().min + Vec2::splat(7.0), Vec2::splat(14.0)),
                egui_lucide::Lucide::Search,
                theme.text_dim,
            );
            ui.add_space(18.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.sources.ui.binding_search)
                    .frame(egui::Frame::NONE)
                    .hint_text("Поиск по всем источникам и внешним показателям")
                    .desired_width(f32::INFINITY),
            );
        });
    });
    ui.add_space(8.0);

    let has_active_metrics = sources
        .iter()
        .any(|source| source.enabled && !source.deleted && !source.metrics.is_empty());
    let candidates = binding_candidates(sources, &app.sources.ui.binding_search);

    if candidates.is_empty() {
        design::muted(
            ui,
            &theme,
            if has_active_metrics {
                "По запросу внешние показатели не найдены"
            } else {
                "Сначала получите список показателей у существующего источника"
            },
        );
        return;
    }

    egui::ScrollArea::vertical()
        .id_salt("external_binding_candidates_scroll")
        .max_height(260.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (source, metric) in candidates {
                render_external_target(ui, &theme, source, metric, actions);
            }
        });
}

pub(super) fn binding_candidates<'a>(
    sources: &'a [SourceConfig],
    search: &str,
) -> Vec<(&'a SourceConfig, &'a ExternalMetric)> {
    let query = search.trim().to_lowercase();
    sources
        .iter()
        .filter(|source| source.enabled && !source.deleted)
        .flat_map(|source| source.metrics.iter().map(move |metric| (source, metric)))
        .filter(|(source, metric)| {
            query.is_empty()
                || source.name.to_lowercase().contains(&query)
                || metric.name.to_lowercase().contains(&query)
                || metric.path.to_lowercase().contains(&query)
        })
        .collect()
}

fn render_external_target(
    ui: &mut egui::Ui,
    theme: &polygram_canvas::Theme,
    source: &SourceConfig,
    metric: &ExternalMetric,
    actions: &mut Vec<Action>,
) {
    design::input_frame(theme, false, false).show(ui, |ui| {
        ui.horizontal(|ui| {
            design::paint_icon(
                ui,
                Rect::from_center_size(ui.cursor().min + Vec2::splat(7.0), Vec2::splat(14.0)),
                design::metric_icon(&metric.icon),
                theme.text_muted,
            );
            ui.add_space(18.0);
            ui.vertical(|ui| {
                design::label(ui, theme, &metric.name);
                design::muted(
                    ui,
                    theme,
                    format!("{} · {}", source_name(source), metric.path),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if design::secondary_button(ui, theme, "Привязать").clicked() {
                    actions.push(Action::AddPendingBinding {
                        source_id: source.id.clone(),
                        metric_id: metric.id.clone(),
                    });
                }
                design::mono(ui, theme, format!("{} {}", metric.value, metric.unit));
            });
        });
    });
    ui.add_space(5.0);
}

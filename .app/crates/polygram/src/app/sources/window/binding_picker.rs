use egui::{Rect, RichText, Vec2};

use super::super::binding_targets::LocalTarget;
use super::super::model::{ExternalMetric, MetricBinding, SourceConfig};
use super::source_name;
use super::Action;
use crate::app::{design, PolygramApp};

const PICKER_CONTENT_INSET: f32 = 60.0;
const PICKER_SEARCH_INPUT_INSET: f32 = 112.0;
const PICKER_HEADER_LABEL_INSET: f32 = 160.0;
const PICKER_ROW_LABEL_INSET: f32 = 220.0;
const PICKER_ROW_CONTENT_INSET: f32 = 40.0;

pub(super) fn render_binding_picker(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    sources: &[SourceConfig],
    targets: &[LocalTarget],
    binding: MetricBinding,
    window_width: f32,
    actions: &mut Vec<Action>,
) {
    let theme = app.canvas.theme.clone();
    let picker_width = (window_width - PICKER_CONTENT_INSET).max(1.0);
    let header_text_width = (picker_width - PICKER_HEADER_LABEL_INSET).max(1.0);
    let search_width = (picker_width - PICKER_SEARCH_INPUT_INSET).max(1.0);
    let target = targets.iter().find(|target| target.binding == binding);
    design::input_frame(&theme, true, false).show(ui, |ui| {
        ui.set_width((picker_width - PICKER_ROW_CONTENT_INSET).max(1.0));
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(header_text_width);
                if let Some(target) = target {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Привязка: {}", target.title))
                                .size(13.0)
                                .color(theme.text),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(&target.location)
                                .size(11.0)
                                .line_height(Some(14.0))
                                .color(theme.text_muted),
                        )
                        .wrap(),
                    );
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
        ui.set_width((picker_width - PICKER_ROW_CONTENT_INSET).max(1.0));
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
                    .desired_width(search_width),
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
        .max_width(picker_width)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (source, metric) in candidates {
                render_external_target(ui, &theme, source, metric, picker_width, actions);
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
    picker_width: f32,
    actions: &mut Vec<Action>,
) {
    let text_width = (picker_width - PICKER_ROW_LABEL_INSET).max(1.0);
    design::input_frame(theme, false, false).show(ui, |ui| {
        ui.set_width((picker_width - PICKER_ROW_CONTENT_INSET).max(1.0));
        ui.horizontal(|ui| {
            design::paint_icon(
                ui,
                Rect::from_center_size(ui.cursor().min + Vec2::splat(7.0), Vec2::splat(14.0)),
                design::metric_icon(&metric.icon),
                theme.text_muted,
            );
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.set_width(text_width);
                ui.add(
                    egui::Label::new(RichText::new(&metric.name).size(13.0).color(theme.text))
                        .wrap(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{} · {}", source_name(source), metric.path))
                            .size(11.0)
                            .line_height(Some(14.0))
                            .color(theme.text_muted),
                    )
                    .wrap(),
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

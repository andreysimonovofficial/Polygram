use egui::{Rect, RichText, Vec2};

use super::super::binding_targets::LocalTarget;
use super::super::model::SourceConfig;
use super::Action;
use crate::app::{design, PolygramApp};

const WINDOW_CONTENT_INSET: f32 = 60.0;
const AWAITING_ROW_CONTENT_INSET: f32 = 40.0;
const AWAITING_ROW_LABEL_INSET: f32 = 170.0;

pub(super) fn render_awaiting_bindings(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    sources: &[SourceConfig],
    targets: &[LocalTarget],
    awaiting: &[LocalTarget],
    window_width: f32,
    actions: &mut Vec<Action>,
) {
    let theme = app.canvas.theme.clone();
    let panel_width = (window_width - WINDOW_CONTENT_INSET).max(1.0);
    design::panel_frame(&theme, false).show(ui, |ui| {
        ui.set_width(panel_width);
        let collapsed = app.sources.ui.awaiting_bindings_collapsed;
        ui.horizontal(|ui| {
            design::section_title(
                ui,
                &theme,
                format!("Ожидающие привязки · {}", awaiting.len()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if design::secondary_button(
                    ui,
                    &theme,
                    if collapsed {
                        "Показать"
                    } else {
                        "Скрыть"
                    },
                )
                .clicked()
                {
                    app.sources.ui.awaiting_bindings_collapsed = !collapsed;
                }
            });
        });
        if collapsed {
            return;
        }
        ui.add_space(8.0);

        if let Some(binding) = app.sources.ui.pending_binding.clone() {
            super::binding_picker::render_binding_picker(
                ui,
                app,
                sources,
                targets,
                binding,
                window_width,
                actions,
            );
            return;
        }

        if targets.is_empty() {
            design::muted(ui, &theme, "На холсте пока нет показателей");
            return;
        }
        if awaiting.is_empty() {
            design::muted(ui, &theme, "Все показатели привязаны");
            return;
        }

        let search = app.sources.ui.view.search.trim().to_lowercase();
        let visible: Vec<&LocalTarget> = awaiting
            .iter()
            .filter(|target| {
                search.is_empty()
                    || target.title.to_lowercase().contains(&search)
                    || target.location.to_lowercase().contains(&search)
                    || target.binding.entry.to_lowercase().contains(&search)
            })
            .collect();
        if visible.is_empty() {
            design::muted(ui, &theme, "По текущему запросу ничего не найдено");
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("awaiting_bindings_scroll")
            .max_height(220.0)
            .max_width(panel_width)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for target in visible {
                    render_awaiting_target(ui, &theme, target, panel_width, actions);
                }
            });
    });
}

fn render_awaiting_target(
    ui: &mut egui::Ui,
    theme: &polygram_canvas::Theme,
    target: &LocalTarget,
    panel_width: f32,
    actions: &mut Vec<Action>,
) {
    let text_width = (panel_width - AWAITING_ROW_LABEL_INSET).max(1.0);
    let frame = design::input_frame(theme, false, false).show(ui, |ui| {
        ui.set_width((panel_width - AWAITING_ROW_CONTENT_INSET).max(1.0));
        ui.horizontal(|ui| {
            design::paint_icon(
                ui,
                Rect::from_center_size(ui.cursor().min + Vec2::splat(7.0), Vec2::splat(14.0)),
                design::metric_icon(&target.icon),
                theme.text_muted,
            );
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.set_width(text_width);
                ui.add(
                    egui::Label::new(RichText::new(&target.title).size(13.0).color(theme.text))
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
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if design::secondary_button(ui, theme, "Привязать").clicked() {
                    actions.push(Action::BeginBinding(target.binding.clone()));
                }
            });
        });
    });
    frame.response.on_hover_text(format!(
        "Процесс #{} · показатель #{}",
        target.binding.object, target.binding.entry
    ));
    ui.add_space(5.0);
}

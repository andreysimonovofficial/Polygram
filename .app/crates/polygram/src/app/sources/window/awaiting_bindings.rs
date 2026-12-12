use egui::{Rect, Vec2};

use super::super::binding_targets::LocalTarget;
use super::super::model::SourceConfig;
use super::Action;
use crate::app::{design, PolygramApp};

pub(super) fn render_awaiting_bindings(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    sources: &[SourceConfig],
    targets: &[LocalTarget],
    awaiting: &[LocalTarget],
    actions: &mut Vec<Action>,
) {
    let theme = app.canvas.theme.clone();
    design::panel_frame(&theme, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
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
                ui, app, sources, targets, binding, actions,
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
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for target in visible {
                    render_awaiting_target(ui, &theme, target, actions);
                }
            });
    });
}

fn render_awaiting_target(
    ui: &mut egui::Ui,
    theme: &polygram_canvas::Theme,
    target: &LocalTarget,
    actions: &mut Vec<Action>,
) {
    let frame = design::input_frame(theme, false, false).show(ui, |ui| {
        ui.horizontal(|ui| {
            design::paint_icon(
                ui,
                Rect::from_center_size(ui.cursor().min + Vec2::splat(7.0), Vec2::splat(14.0)),
                design::metric_icon(&target.icon),
                theme.text_muted,
            );
            ui.add_space(18.0);
            ui.vertical(|ui| {
                design::label(ui, theme, &target.title);
                design::muted(ui, theme, &target.location);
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

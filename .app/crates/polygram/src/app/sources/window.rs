//! Главное окно источников в визуальной системе референса Stitch.

use egui::{CornerRadius, Margin, Rect, Sense, Stroke, StrokeKind, Vec2};
use polygram_core::runtime::Published;

use super::binding_targets::{awaiting_targets, local_targets, LocalTarget};
use super::editor_window;
use super::model::{ExternalMetric, MetricBinding, SourceConfig};
use crate::app::{design, PolygramApp};

const SCREEN_MARGIN: f32 = 24.0;
const DEFAULT_WINDOW_WIDTH: f32 = 860.0;
const MIN_WINDOW_WIDTH: f32 = 680.0;

#[derive(Clone)]
pub(crate) enum Action {
    SelectSource(String),
    SelectMetric(String),
    ClearMetric,
    AddSource,
    EditSource(String),
    Refresh(String, bool),
    Delete(String),
    Restore(String),
    BeginBinding(MetricBinding),
    CancelPendingBinding,
    AddPendingBinding {
        source_id: String,
        metric_id: String,
    },
    AddBinding {
        source_id: String,
        metric_id: String,
        binding: MetricBinding,
    },
    RemoveBinding {
        source_id: String,
        metric_id: String,
        binding: MetricBinding,
    },
}

/// Отображает окно источников и связанные модальные сценарии.
pub fn render(app: &mut PolygramApp, ctx: &egui::Context, published: &Published) {
    let mut actions = Vec::new();
    if app.sources.ui.view.open {
        ensure_selection(app);
        let sources = app.sources.registry().sources().to_vec();
        let selected_source = app
            .sources
            .ui
            .view
            .selected_source
            .as_ref()
            .and_then(|id| sources.iter().find(|source| source.id == *id))
            .cloned();
        let targets = local_targets(&app.engine, &published.geometry);
        let awaiting = awaiting_targets(&app.engine, &published.geometry, app.sources.registry());
        let window_id = egui::Id::new("sources_window");
        let screen_rect = ctx.viewport_rect();
        let available_width = (screen_rect.width() - 2.0 * SCREEN_MARGIN).max(1.0);
        let min_width = MIN_WINDOW_WIDTH.min(available_width);
        let width = app
            .sources
            .ui
            .view
            .window_size
            .map(|[width, _]| width)
            .unwrap_or(DEFAULT_WINDOW_WIDTH)
            .clamp(min_width, available_width);
        let height = (screen_rect.height() - 2.0 * SCREEN_MARGIN).max(1.0);
        let top = screen_rect.top() + SCREEN_MARGIN;
        let mut window = egui::Window::new("")
            .id(window_id)
            .title_bar(false)
            .drag_area(egui::containers::WindowDrag::Off)
            .frame(design::window_frame(&app.canvas.theme))
            .default_size([width, height])
            .min_width(min_width)
            .min_height(height)
            .max_height(height)
            .resizable(true)
            .collapsible(false);
        if let Some([x, _]) = app.sources.ui.view.window_position {
            window = window.current_pos([x, top]);
        } else {
            window = window.default_pos([screen_rect.center().x - width / 2.0, top]);
        }
        let response = window.show(ctx, |ui| {
            let header_dragged = render_header(ui, app, &mut actions, window_id);
            egui::Frame::new()
                .inner_margin(Margin {
                    left: 20,
                    top: 0,
                    right: 20,
                    bottom: 20,
                })
                .show(ui, |ui| {
                    render_search(ui, app);
                    ui.add_space(12.0);
                    egui::ScrollArea::vertical()
                        .id_salt("sources_content_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            render_awaiting_bindings(
                                ui,
                                app,
                                &sources,
                                &targets,
                                &awaiting,
                                &mut actions,
                            );
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(250.0);
                                    render_source_list(ui, app, &sources, &mut actions);
                                });
                                ui.add_space(12.0);
                                ui.vertical(|ui| {
                                    if let Some(source) = selected_source {
                                        render_selected_source(
                                            ui,
                                            app,
                                            &source,
                                            &targets,
                                            &mut actions,
                                        );
                                    } else {
                                        design::empty_state(
                                            ui,
                                            &app.canvas.theme,
                                            "Добавьте первый источник",
                                        );
                                    }
                                });
                            });
                        });
                });
            header_dragged
        });
        if let Some(response) = response {
            let rect = response.response.rect;
            if response.inner != Some(true) {
                app.sources.ui.view.window_position = Some([rect.left(), rect.top()]);
            }
            app.sources.ui.view.window_size = Some([rect.width(), rect.height()]);
        }
    }

    for action in actions {
        match action {
            Action::SelectSource(id) => {
                app.sources.ui.view.selected_source = Some(id);
                app.sources.ui.view.selected_metric = None;
            }
            Action::SelectMetric(id) => app.sources.ui.view.selected_metric = Some(id),
            Action::ClearMetric => app.sources.ui.view.selected_metric = None,
            Action::AddSource => app.sources.add_source(),
            Action::EditSource(id) => app.sources.edit_source(&id),
            Action::Refresh(id, discover) => app.sources.refresh_source(&id, discover),
            Action::Delete(id) => app.sources.ui.confirm_delete = Some(id),
            Action::Restore(id) => app.sources.registry_mut().set_deleted(&id, false),
            Action::BeginBinding(binding) => app.sources.open_for_binding(binding),
            Action::CancelPendingBinding => {
                app.sources.ui.pending_binding = None;
                app.sources.ui.binding_search.clear();
            }
            Action::AddPendingBinding {
                source_id,
                metric_id,
            } => complete_pending_binding(app, &source_id, &metric_id),
            Action::AddBinding {
                source_id,
                metric_id,
                binding,
            } => {
                app.sources.add_binding(&source_id, &metric_id, binding);
                app.sources.refresh_source(&source_id, false);
            }
            Action::RemoveBinding {
                source_id,
                metric_id,
                binding,
            } => {
                app.sources
                    .registry_mut()
                    .remove_binding(&source_id, &metric_id, &binding);
            }
        }
    }
    render_delete_confirmation(app, ctx);
    editor_window::render(app, ctx);
}

fn complete_pending_binding(app: &mut PolygramApp, source_id: &str, metric_id: &str) {
    let source_is_active = app.sources.registry().get(source_id).is_some_and(|source| {
        source.enabled
            && !source.deleted
            && source.metrics.iter().any(|metric| metric.id == metric_id)
    });
    if let Some(binding) = app.sources.ui.pending_binding.take() {
        if source_is_active
            && app
                .engine
                .find_entry(&binding.object, &binding.entry)
                .is_ok()
        {
            app.sources.add_binding(source_id, metric_id, binding);
            app.sources.refresh_source(source_id, false);
        }
    }
    app.sources.ui.binding_search.clear();
}

fn render_header(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    actions: &mut Vec<Action>,
    window_id: egui::Id,
) -> bool {
    let theme = &app.canvas.theme;
    let mut dragged = false;
    egui::Frame::new()
        .fill(theme.window_bg)
        .inner_margin(Margin {
            left: 20,
            top: 18,
            right: 20,
            bottom: 14,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let title = design::window_title(ui, theme, "Источники");
                let mut drag_rect = title.rect;
                drag_rect.max.x = drag_rect.min.x + 240.0;
                dragged = design::drag_window(
                    ui,
                    window_id,
                    drag_rect,
                    &mut app.sources.ui.view.window_position,
                )
                .dragged();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if design::icon_button(ui, theme, egui_lucide::Lucide::X, "Закрыть").clicked()
                    {
                        app.sources.ui.view.open = false;
                    }
                    if design::secondary_button(ui, theme, "+ Добавить источник").clicked()
                    {
                        actions.push(Action::AddSource);
                    }
                });
            });
        });
    dragged
}

fn render_search(ui: &mut egui::Ui, app: &mut PolygramApp) {
    let theme = &app.canvas.theme;
    design::input_frame(theme, false, false).show(ui, |ui| {
        ui.horizontal(|ui| {
            design::paint_icon(
                ui,
                Rect::from_center_size(ui.cursor().min + Vec2::splat(7.0), Vec2::splat(14.0)),
                egui_lucide::Lucide::Search,
                theme.text_dim,
            );
            ui.add_space(18.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.sources.ui.view.search)
                    .frame(egui::Frame::NONE)
                    .hint_text("Поиск по источникам и показателям")
                    .desired_width(f32::INFINITY),
            );
        });
    });
}

fn render_awaiting_bindings(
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
            render_binding_picker(ui, app, sources, targets, binding, actions);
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

fn render_binding_picker(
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

fn binding_candidates<'a>(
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

fn ensure_selection(app: &mut PolygramApp) {
    let sources = app.sources.registry().sources();
    let valid = app
        .sources
        .ui
        .view
        .selected_source
        .as_ref()
        .map(|id| sources.iter().any(|source| source.id == *id))
        .unwrap_or(false);
    if !valid {
        app.sources.ui.view.selected_source = sources.first().map(|source| source.id.clone());
        app.sources.ui.view.selected_metric = None;
    }
}

fn render_source_list(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    sources: &[SourceConfig],
    actions: &mut Vec<Action>,
) {
    let theme = &app.canvas.theme;
    let search = app.sources.ui.view.search.to_lowercase();
    for source in sources.iter().filter(|source| {
        search.is_empty()
            || source.name.to_lowercase().contains(&search)
            || source.metrics.iter().any(|metric| {
                metric.name.to_lowercase().contains(&search)
                    || metric.path.to_lowercase().contains(&search)
            })
    }) {
        let selected = app.sources.ui.view.selected_source.as_ref() == Some(&source.id);
        let frame = design::panel_frame(theme, selected).show(ui, |ui| {
            ui.horizontal(|ui| {
                source_icon_box(ui, theme, source);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    design::section_title(ui, theme, source_name(source));
                    ui.horizontal(|ui| {
                        design::status_dot(ui, source_status_color(app, source));
                        design::muted(ui, theme, source_status_text(app, source));
                    });
                });
            });
        });
        let response = ui.interact(
            frame.response.rect,
            egui::Id::new(("source_card", &source.id)),
            Sense::click(),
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
        ui.add_space(8.0);
    }
    if sources.is_empty() {
        design::empty_state(ui, theme, "Пока нет источников");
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

fn render_selected_source(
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
            super::metric_detail::render(ui, app, source, metric, local_targets, actions);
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

fn render_delete_confirmation(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(source_id) = app.sources.ui.confirm_delete.clone() else {
        return;
    };
    egui::Modal::new(egui::Id::new("delete_source_confirmation"))
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .frame(design::window_frame(&app.canvas.theme))
        .show(ctx, |ui| {
            ui.set_width(400.0);
            let theme = &app.canvas.theme;
            egui::Frame::new()
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    design::window_title(ui, theme, "Удалить источник");
                    ui.add_space(12.0);
                    design::label(
                        ui,
                        theme,
                        "Связи будут отключены. Последние значения и история сохранятся.",
                    );
                    ui.add_space(18.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if design::primary_button(ui, theme, "Удалить").clicked() {
                            app.sources.registry_mut().set_deleted(&source_id, true);
                            app.sources.ui.confirm_delete = None;
                        }
                        if design::secondary_button(ui, theme, "Отмена").clicked() {
                            app.sources.ui.confirm_delete = None;
                        }
                    });
                });
        });
}

pub(crate) fn source_name(source: &SourceConfig) -> String {
    if source.name.trim().is_empty() {
        "Без названия".to_owned()
    } else {
        source.name.clone()
    }
}

fn source_status_text(app: &PolygramApp, source: &SourceConfig) -> String {
    if app.sources.is_in_flight(&source.id) {
        "Синхронизация…".to_owned()
    } else if source.deleted {
        "Отключён".to_owned()
    } else if source.last_error.is_some() {
        "Ошибка соединения".to_owned()
    } else if let Some(last) = source.last_sync {
        format!("Обновлено {}", last.format("%H:%M:%S"))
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
    use crate::app::persistence::{self, set_path_for_tests};
    use crate::app::sources::model::{unique_id, FetchedMetric};
    use crate::app::sources::SourcesState;
    use polygram_canvas::register_inter_fonts;
    use polygram_core::{Command, Direction, Engine, MetricKind, MetricValue, NodeKind, Scope};

    fn add_process_with_views(app: &mut PolygramApp) {
        app.engine
            .apply_batch(
                Scope::Root,
                vec![
                    Command::AddObject {
                        id: Some("process".into()),
                        name: "Процесс".into(),
                        kind: NodeKind::Process,
                        author: None,
                        at: None,
                        parent: None,
                        direction: None,
                    },
                    Command::AddMetricDef {
                        id: Some("views_def".into()),
                        name: "Просмотры".into(),
                        kind: MetricKind::Number,
                        unit: String::new(),
                        api: None,
                    },
                    Command::AddMetricEntry {
                        object: "process".into(),
                        dir: Direction::Result,
                        id: Some("views".into()),
                        metric_def: "views_def".into(),
                        name: "Просмотры".into(),
                        value: MetricValue::Null,
                        required: MetricValue::Null,
                        max: None,
                        fact: MetricValue::Null,
                    },
                ],
            )
            .expect("create binding target");
    }

    #[test]
    fn reference_windows_render_together_without_panics() {
        let directory =
            std::env::temp_dir().join(format!("polygram_sources_ui_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create UI test directory");
        let mut app = PolygramApp::new();
        set_path_for_tests(&mut app, directory.join("workspace.json"));
        app.engine = Engine::new();
        app.sources = SourcesState::new();
        add_process_with_views(&mut app);
        let mut source = SourceConfig::new();
        source.name = "Проверка API".to_owned();
        source.apply_fetch(
            &[FetchedMetric {
                path: "$.subscribers".to_owned(),
                name: "Подписчики".to_owned(),
                value: serde_json::json!(42),
            }],
            true,
            chrono::Utc::now(),
        );
        let source_id = source.id.clone();
        let metric_id = source.metrics[0].id.clone();
        app.sources.registry_mut().add_source(source);
        app.sources.ui.view.open = true;
        app.sources.ui.view.selected_source = Some(source_id.clone());
        app.sources.ui.view.selected_metric = Some(metric_id);
        app.sources.ui.view.window_position = Some([40.0, 500.0]);
        app.sources.ui.view.window_size = Some([900.0, 120.0]);
        app.sources.ui.confirm_delete = Some(source_id);
        app.sources.add_source();
        let context = egui::Context::default();
        register_inter_fonts(&context);
        app.canvas.theme.apply_egui_style(&context);
        let published = app.published();
        let mut output = context.run_pass(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 900.0),
                )),
                ..egui::RawInput::default()
            },
            |context| {
                render(&mut app, context, &published);
            },
        );
        output.textures_delta.clear();
        let sources_rect = context
            .memory(|memory| memory.area_rect(egui::Id::new("sources_window")))
            .expect("sources window rectangle");
        assert!((sources_rect.top() - SCREEN_MARGIN).abs() < 0.01);
        assert!((sources_rect.bottom() - (900.0 - SCREEN_MARGIN)).abs() < 0.01);
        assert!((sources_rect.width() - 900.0).abs() < 0.01);
        assert!(app.sources.ui.view.open);
        assert!(app.sources.ui.editor.is_some());
        assert!(app.sources.ui.confirm_delete.is_some());

        app.sources.open_for_binding(MetricBinding {
            object: "process".into(),
            entry: "views".into(),
        });
        let published = app.published();
        let mut output = context.run_pass(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 900.0),
                )),
                ..egui::RawInput::default()
            },
            |context| {
                render(&mut app, context, &published);
            },
        );
        output.textures_delta.clear();
        assert!(app.sources.ui.pending_binding.is_some());
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove UI test directory");
    }

    #[test]
    fn binding_candidates_cover_all_active_sources_and_filter_search() {
        let make_source = |name: &str, metric_name: &str| {
            let mut source = SourceConfig::new();
            source.name = name.into();
            source.apply_fetch(
                &[FetchedMetric {
                    path: format!("$.{metric_name}"),
                    name: metric_name.into(),
                    value: serde_json::json!(1),
                }],
                true,
                chrono::Utc::now(),
            );
            source
        };
        let youtube = make_source("YouTube", "views");
        let youtube_id = youtube.id.clone();
        let bank = make_source("Monobank", "balance");
        let bank_id = bank.id.clone();
        let mut deleted = make_source("Old API", "hidden");
        deleted.deleted = true;
        deleted.enabled = false;
        let sources = vec![youtube, bank, deleted];

        let all = binding_candidates(&sources, "");
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|(source, _)| source.id == youtube_id));
        assert!(all.iter().any(|(source, _)| source.id == bank_id));
        assert_eq!(binding_candidates(&sources, "balance").len(), 1);
        assert_eq!(binding_candidates(&sources, "youtube").len(), 1);
        assert_eq!(binding_candidates(&sources, "$.views").len(), 1);
        assert!(binding_candidates(&sources, "hidden").is_empty());
    }

    #[test]
    fn pending_binding_applies_cached_value_and_survives_restore() {
        let directory = std::env::temp_dir().join(unique_id("polygram_pending_binding"));
        std::fs::create_dir_all(&directory).expect("create binding test directory");
        let workspace_path = directory.join("workspace.json");
        let mut app = PolygramApp::new();
        set_path_for_tests(&mut app, workspace_path.clone());
        app.engine = Engine::new();
        app.sources = SourcesState::new();
        add_process_with_views(&mut app);
        let mut source = SourceConfig::new();
        source.apply_fetch(
            &[FetchedMetric {
                path: "$.views".into(),
                name: "views".into(),
                value: serde_json::json!(42),
            }],
            true,
            chrono::Utc::now(),
        );
        let source_id = source.id.clone();
        let metric_id = source.metrics[0].id.clone();
        app.sources.registry_mut().add_source(source);
        app.sources.open_for_binding(MetricBinding {
            object: "process".into(),
            entry: "views".into(),
        });
        app.sources.ui.binding_search = "views".into();

        complete_pending_binding(&mut app, &source_id, &metric_id);
        app.tick_sources();

        assert!(app.sources.ui.pending_binding.is_none());
        assert!(app.sources.ui.binding_search.is_empty());
        let (_, entry_ix) = app.engine.find_entry("process", "views").expect("entry");
        assert_eq!(
            app.engine.values().value[entry_ix.idx()],
            MetricValue::Number(42.0)
        );
        assert!(
            awaiting_targets(&app.engine, &app.engine.geometry(), app.sources.registry())
                .is_empty()
        );
        persistence::save_now_result(&mut app).expect("save bound workspace");
        let snapshot: persistence::WorkspaceSnapshot =
            serde_json::from_slice(&std::fs::read(&workspace_path).expect("read bound workspace"))
                .expect("decode bound workspace");

        let mut restored = PolygramApp::new();
        set_path_for_tests(&mut restored, workspace_path);
        restored.engine = Engine::new();
        restored.sources = SourcesState::new();
        persistence::restore(&mut restored, snapshot).expect("restore bound workspace");
        let (_, restored_ix) = restored
            .engine
            .find_entry("process", "views")
            .expect("restored entry");
        assert_eq!(
            restored.engine.values().value[restored_ix.idx()],
            MetricValue::Number(42.0)
        );
        assert!(awaiting_targets(
            &restored.engine,
            &restored.engine.geometry(),
            restored.sources.registry()
        )
        .is_empty());

        drop(app);
        drop(restored);
        std::fs::remove_dir_all(directory).expect("remove binding test directory");
    }
}

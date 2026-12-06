//! Главное окно источников: поиск, источники, внешние показатели и привязки.

use egui_lucide::Lucide;
use polygram_core::{runtime::Published, Direction, MetricKind};

use super::editor_window;
use super::model::{MetricBinding, SourceConfig};
use crate::app::PolygramApp;

#[derive(Clone)]
enum Action {
    SelectSource(String),
    SelectMetric(String),
    AddSource,
    EditSource(String),
    Refresh(String, bool),
    Delete(String),
    Restore(String),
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

#[derive(Clone)]
struct LocalTarget {
    binding: MetricBinding,
    label: String,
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
        let local_targets = local_targets(published);
        let mut open = true;
        let mut window = egui::Window::new("Источники")
            .id(egui::Id::new("sources_window"))
            .open(&mut open)
            .default_size([920.0, 600.0])
            .min_size([680.0, 420.0]);
        if let Some(position) = app.sources.ui.view.window_position {
            window = window.default_pos(position);
        }
        if let Some(size) = app.sources.ui.view.window_size {
            window = window.default_size(size);
        }
        let response = window.show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add(Lucide::Search.size(16.0));
                ui.add(
                    egui::TextEdit::singleline(&mut app.sources.ui.view.search)
                        .hint_text("Поиск источников и показателей")
                        .desired_width(300.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Добавить источник").clicked() {
                        actions.push(Action::AddSource);
                    }
                });
            });
            ui.add_space(8.0);
            if let Some(binding) = app.sources.ui.pending_binding.clone() {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "Привязка к «{}» / «{}». Выберите внешний показатель.",
                        binding.object, binding.entry
                    ));
                    if ui.small_button("Отмена").clicked() {
                        app.sources.ui.pending_binding = None;
                    }
                });
                ui.add_space(6.0);
            }
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(245.0, ui.available_height()),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| render_source_list(ui, app, &sources, &mut actions),
                );
                ui.separator();
                ui.vertical(|ui| {
                    if let Some(source) = selected_source {
                        render_selected_source(ui, app, &source, &local_targets, &mut actions);
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                "Добавьте источник, чтобы получить список внешних показателей",
                            );
                        });
                    }
                });
            });
        });
        if let Some(response) = response {
            let rect = response.response.rect;
            app.sources.ui.view.window_position = Some([rect.left(), rect.top()]);
            app.sources.ui.view.window_size = Some([rect.width(), rect.height()]);
        }
        app.sources.ui.view.open = open;
    }

    for action in actions {
        match action {
            Action::SelectSource(id) => {
                app.sources.ui.view.selected_source = Some(id);
                app.sources.ui.view.selected_metric = None;
            }
            Action::SelectMetric(id) => app.sources.ui.view.selected_metric = Some(id),
            Action::AddSource => app.sources.add_source(),
            Action::EditSource(id) => app.sources.edit_source(&id),
            Action::Refresh(id, discover) => app.sources.refresh_source(&id, discover),
            Action::Delete(id) => app.sources.ui.confirm_delete = Some(id),
            Action::Restore(id) => app.sources.registry_mut().set_deleted(&id, false),
            Action::AddPendingBinding {
                source_id,
                metric_id,
            } => {
                if let Some(binding) = app.sources.ui.pending_binding.take() {
                    app.sources.add_binding(&source_id, &metric_id, binding);
                    app.sources.refresh_source(&source_id, false);
                }
            }
            Action::AddBinding {
                source_id,
                metric_id,
                binding,
            } => {
                app.sources
                    .registry_mut()
                    .add_binding(&source_id, &metric_id, binding);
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
    ui.strong("Источники");
    ui.add_space(6.0);
    let search = app.sources.ui.view.search.to_lowercase();
    egui::ScrollArea::vertical()
        .id_salt("sources_list")
        .show(ui, |ui| {
            for source in sources.iter().filter(|source| {
                search.is_empty()
                    || source.name.to_lowercase().contains(&search)
                    || source.metrics.iter().any(|metric| {
                        metric.name.to_lowercase().contains(&search)
                            || metric.path.to_lowercase().contains(&search)
                    })
            }) {
                let selected = app.sources.ui.view.selected_source.as_ref() == Some(&source.id);
                let response = ui.selectable_label(
                    selected,
                    format!("{}  {}", source_icon(&source.icon), source_name(source)),
                );
                if response.clicked() {
                    actions.push(Action::SelectSource(source.id.clone()));
                }
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let status = if app.sources.is_in_flight(&source.id) {
                        "Синхронизация…".to_owned()
                    } else if source.deleted {
                        "Отключён".to_owned()
                    } else if source.last_error.is_some() {
                        "Ошибка".to_owned()
                    } else if let Some(last) = source.last_sync {
                        format!("Обновлено {}", last.format("%H:%M:%S"))
                    } else {
                        "Ожидает подключения".to_owned()
                    };
                    ui.small(status);
                });
                ui.add_space(4.0);
            }
        });
}

fn render_selected_source(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    source: &SourceConfig,
    local_targets: &[LocalTarget],
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.heading(source_name(source));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if source.deleted {
                if ui.button("Восстановить").clicked() {
                    actions.push(Action::Restore(source.id.clone()));
                }
            } else {
                if ui.button("Удалить").clicked() {
                    actions.push(Action::Delete(source.id.clone()));
                }
                if ui.button("Настроить").clicked() {
                    actions.push(Action::EditSource(source.id.clone()));
                }
            }
        });
    });
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!source.deleted, egui::Button::new("Обновить всё"))
            .clicked()
        {
            actions.push(Action::Refresh(source.id.clone(), false));
        }
        if ui
            .add_enabled(
                !source.deleted,
                egui::Button::new("Получить список показателей"),
            )
            .clicked()
        {
            actions.push(Action::Refresh(source.id.clone(), true));
        }
        ui.label(format!("Показателей: {}", source.metrics.len()));
    });
    if let Some(error) = &source.last_error {
        ui.colored_label(egui::Color32::LIGHT_RED, error);
    }
    ui.separator();

    if let Some(metric_id) = app.sources.ui.view.selected_metric.clone() {
        if let Some(metric) = source.metrics.iter().find(|metric| metric.id == metric_id) {
            if ui.button("← Все показатели").clicked() {
                app.sources.ui.view.selected_metric = None;
            }
            ui.add_space(6.0);
            render_metric_detail(ui, app, source, metric, local_targets, actions);
            return;
        }
    }

    let search = app.sources.ui.view.search.to_lowercase();
    egui::ScrollArea::vertical()
        .id_salt("source_metrics")
        .show(ui, |ui| {
            for metric in source.metrics.iter().filter(|metric| {
                search.is_empty()
                    || metric.name.to_lowercase().contains(&search)
                    || metric.path.to_lowercase().contains(&search)
            }) {
                ui.horizontal(|ui| {
                    ui.label(metric_icon(&metric.icon));
                    let response = ui.selectable_label(false, &metric.name);
                    if response.clicked() {
                        actions.push(Action::SelectMetric(metric.id.clone()));
                    }
                    ui.label(format!("{} {}", metric.value, metric.unit));
                    if app.sources.ui.pending_binding.is_some()
                        && ui.small_button("Привязать").clicked()
                    {
                        actions.push(Action::AddPendingBinding {
                            source_id: source.id.clone(),
                            metric_id: metric.id.clone(),
                        });
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.small(format!(
                        "{} · привязок: {}",
                        metric.path,
                        metric.bindings.len()
                    ));
                });
                ui.separator();
            }
            if source.metrics.is_empty() {
                ui.label("Нажмите «Получить список показателей» после настройки соединения.");
            }
        });
}

fn render_metric_detail(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    source: &SourceConfig,
    metric: &super::model::ExternalMetric,
    local_targets: &[LocalTarget],
    actions: &mut Vec<Action>,
) {
    ui.strong(&metric.name);
    ui.label(format!("Путь: {}", metric.path));
    ui.label(format!(
        "Текущее значение: {} {}",
        metric.value, metric.unit
    ));
    if let Some(updated) = metric.updated_at {
        ui.small(format!(
            "Обновлено: {}",
            updated.format("%d.%m.%Y %H:%M:%S UTC")
        ));
    }
    ui.small(format!("Сохранено наблюдений: {}", metric.history.len()));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label("Название:");
        let mut name = metric.name.clone();
        if ui.text_edit_singleline(&mut name).changed() {
            app.sources.registry_mut().update_metric(
                &source.id,
                &metric.id,
                name,
                metric.icon.clone(),
                metric.kind,
                metric.unit.clone(),
                metric.scale,
            );
        }
    });
    ui.horizontal(|ui| {
        ui.label("Единица:");
        let mut unit = metric.unit.clone();
        if ui.text_edit_singleline(&mut unit).changed() {
            app.sources.registry_mut().update_metric(
                &source.id,
                &metric.id,
                metric.name.clone(),
                metric.icon.clone(),
                metric.kind,
                unit,
                metric.scale,
            );
        }
        ui.label("Множитель:");
        let mut scale = metric.scale;
        if ui
            .add(egui::DragValue::new(&mut scale).speed(0.01))
            .changed()
        {
            app.sources.registry_mut().update_metric(
                &source.id,
                &metric.id,
                metric.name.clone(),
                metric.icon.clone(),
                metric.kind,
                metric.unit.clone(),
                scale,
            );
        }
    });
    ui.horizontal(|ui| {
        ui.label("Иконка:");
        let mut icon = metric.icon.clone();
        egui::ComboBox::from_id_salt("external_metric_icon")
            .selected_text(&icon)
            .show_ui(ui, |ui| {
                for candidate in ["number", "money", "text", "date", "binary"] {
                    ui.selectable_value(&mut icon, candidate.to_owned(), candidate);
                }
            });
        if icon != metric.icon {
            app.sources.registry_mut().update_metric(
                &source.id,
                &metric.id,
                metric.name.clone(),
                icon,
                metric.kind,
                metric.unit.clone(),
                metric.scale,
            );
        }
        ui.label("Тип:");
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
            app.sources.registry_mut().update_metric(
                &source.id,
                &metric.id,
                metric.name.clone(),
                metric.icon.clone(),
                kind,
                metric.unit.clone(),
                metric.scale,
            );
        }
    });
    ui.separator();
    ui.strong("Привязанные показатели Polygram");
    for binding in &metric.bindings {
        ui.horizontal(|ui| {
            ui.label(format!("{} / {}", binding.object, binding.entry));
            if ui.small_button("Отвязать").clicked() {
                actions.push(Action::RemoveBinding {
                    source_id: source.id.clone(),
                    metric_id: metric.id.clone(),
                    binding: binding.clone(),
                });
            }
        });
    }
    if local_targets.is_empty() {
        ui.label("Сначала создайте показатель в Запросе или Результате Процесса.");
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
                .unwrap_or_else(|| "Выберите показатель".to_owned()),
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
    if let Some(binding) = app.sources.ui.binding_selection.clone() {
        if ui.button("Добавить привязку").clicked() {
            actions.push(Action::AddBinding {
                source_id: source.id.clone(),
                metric_id: metric.id.clone(),
                binding,
            });
        }
    }
}

fn render_delete_confirmation(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(source_id) = app.sources.ui.confirm_delete.clone() else {
        return;
    };
    egui::Window::new("Удалить источник")
        .id(egui::Id::new("delete_source_confirmation"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label("Связи будут отключены. Последние значения и история сохранятся.");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Удалить").clicked() {
                    app.sources.registry_mut().set_deleted(&source_id, true);
                    app.sources.ui.confirm_delete = None;
                }
                if ui.button("Отмена").clicked() {
                    app.sources.ui.confirm_delete = None;
                }
            });
        });
}

fn local_targets(published: &Published) -> Vec<LocalTarget> {
    let mut targets = Vec::new();
    for object in &published.geometry.objects {
        for (direction, entries) in [
            (Direction::Request, &object.requests),
            (Direction::Result, &object.results),
        ] {
            for entry in entries {
                targets.push(LocalTarget {
                    binding: MetricBinding {
                        object: object.id.clone(),
                        entry: entry.name.clone(),
                    },
                    label: format!(
                        "{} / {} / {}",
                        object.name,
                        match direction {
                            Direction::Request => "Запрос",
                            Direction::Result => "Результат",
                        },
                        entry.name
                    ),
                });
            }
        }
    }
    targets
}

fn metric_icon(icon: &str) -> &'static str {
    match icon {
        "money" => "$",
        "text" => "T",
        "date" => "D",
        "binary" => "0/1",
        _ => "#",
    }
}

fn source_name(source: &SourceConfig) -> String {
    if source.name.trim().is_empty() {
        "Без названия".to_owned()
    } else {
        source.name.clone()
    }
}

fn source_icon(icon: &str) -> &'static str {
    match icon {
        "database" => "▦",
        "video" => "▶",
        "bank" => "◆",
        _ => "↗",
    }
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

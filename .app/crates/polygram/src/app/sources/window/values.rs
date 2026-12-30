//! Значения подключения: что из них показывать на карте и как часто обновлять.

use crate::app::controls;
use chrono::Utc;
use egui::Ui;
use egui_lucide::Lucide;
use polygram_core::{Direction, NodeKind};

use super::{footer, list::ago, problem, Step};
use crate::app::interaction::metric::{kit, Draft, From, MetricDialog};
use crate::app::sidebar::{result_report::with_unit, style};
use crate::app::sources::catalog::{explain, EVERY};
use crate::app::sources::model::{ExternalMetric, MetricBinding, RefreshMode};
use crate::app::PolygramApp;

/// Больше стольких значений — появляется поиск.
const SEARCH_FROM: usize = 8;

pub(super) fn render(ui: &mut Ui, app: &mut PolygramApp, id: &str, next: &mut Option<Step>) {
    let Some(source) = app.sources.registry().get(id).cloned() else {
        return;
    };
    let wanted = super::pending_title(app);
    if let Some(name) = &wanted {
        kit::note(ui, format!("Выберите значение для показателя «{name}»"));
    } else {
        kit::note(ui, "Что показывать на карте?");
        choose_process(ui, app, &source.metrics);
    }
    if source.metrics.len() > SEARCH_FROM {
        ui.add(controls::field(&mut app.sources.ui.search).hint_text("Найти значение"));
    }
    let search = app.sources.ui.search.trim().to_lowercase();
    let mut clicked = None;
    for metric in source.metrics.iter().filter(|metric| {
        search.is_empty()
            || metric.name.to_lowercase().contains(&search)
            || metric.path.to_lowercase().contains(&search)
    }) {
        let live = |binding: &&MetricBinding| {
            app.engine
                .find_entry(&binding.object, &binding.entry)
                .is_ok()
        };
        let shown = metric.bindings.iter().any(|binding| live(&binding));
        let place = if shown {
            metric
                .bindings
                .iter()
                .filter(live)
                .map(|binding| place(app, binding))
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            "Не показывается".to_owned()
        };
        let icon = if shown { Lucide::Check } else { Lucide::Plus };
        if controls::line(
            ui,
            icon,
            &metric.name,
            &place,
            &with_unit(&metric.value, &metric.unit),
            shown,
        )
        .clicked()
        {
            clicked = Some(metric.clone());
        }
    }
    if source.metrics.is_empty() {
        let waiting = app.sources.is_in_flight(id);
        kit::note(
            ui,
            if waiting {
                "Ищу значения…"
            } else {
                "Сервис пока не прислал ни одного значения"
            },
        );
    }
    if let Some(metric) = clicked {
        app.sources.ui.error = None;
        if let Some(binding) = app.sources.ui.pending_binding.take() {
            match app.bind_service_value(id, &metric.id, binding.clone()) {
                Ok(()) => *next = None,
                Err(error) => {
                    app.sources.ui.error = Some(error);
                    app.sources.ui.pending_binding = Some(binding);
                }
            }
        } else if !metric.bindings.iter().any(|binding| {
            app.engine
                .find_entry(&binding.object, &binding.entry)
                .is_ok()
        }) {
            if let Err(error) = app.show_on_map(id, &metric) {
                app.sources.ui.error = Some(error);
            }
        } else {
            for binding in &metric.bindings {
                app.sources
                    .registry_mut()
                    .remove_binding(id, &metric.id, binding);
            }
        }
    }
    kit::heading(ui, "Обновлять");
    kit::row(ui, |ui| {
        let now =
            (source.refresh_mode == RefreshMode::Interval).then_some(source.refresh_interval_secs);
        // Период, который задал агент, виден рядом с готовыми.
        let own = now.filter(|_| EVERY.iter().all(|(_, seconds)| *seconds != now));
        let own = own.map(|seconds| {
            (
                format!(
                    "каждые {}",
                    if seconds < 60 {
                        format!("{seconds} сек")
                    } else {
                        format!("{} мин", seconds / 60)
                    }
                ),
                now,
            )
        });
        for (name, seconds) in own
            .into_iter()
            .chain(EVERY.map(|(name, seconds)| (name.to_owned(), seconds)))
        {
            if controls::tab(ui, &name, seconds == now) {
                let mut source = source.clone();
                source.refresh_mode = if seconds.is_some() {
                    RefreshMode::Interval
                } else {
                    RefreshMode::Manual
                };
                source.refresh_interval_secs = seconds.unwrap_or(source.refresh_interval_secs);
                app.sources.registry_mut().update_source(source);
            }
        }
    });
    let error = app
        .sources
        .ui
        .error
        .clone()
        .or_else(|| source.last_error.as_deref().map(explain));
    if let Some(error) = error {
        problem(ui, &error);
    } else if app.sources.is_in_flight(id) {
        kit::note(ui, "Обновляю…");
    } else if let Some(time) = source.last_sync {
        kit::note(ui, format!("Обновлено {}", ago(time, Utc::now())));
    }
    footer(ui, |ui| {
        if controls::main(ui, "Готово").clicked() {
            *next = Some(Step::List);
        }
        if controls::plain(ui, "Обновить сейчас").clicked() {
            app.sources.refresh_source(id, true);
        }
        if controls::plain(ui, "Настроить").clicked() {
            app.sources.edit_source(id);
            *next = Some(Step::Connect);
        }
        if controls::plain(ui, "Отключить").clicked() {
            *next = Some(Step::Remove(id.to_owned()));
        }
    });
}

/// Где сейчас видно значение.
fn place(app: &PolygramApp, binding: &MetricBinding) -> String {
    let Some(object) = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == binding.object)
    else {
        return "Показатель удалён с карты".to_owned();
    };
    let side = if object
        .requests
        .iter()
        .any(|entry| entry.name == binding.entry)
    {
        "Запрос"
    } else {
        "Результат"
    };
    let own = object
        .requests
        .iter()
        .chain(&object.results)
        .find(|entry| entry.name == binding.entry);
    match own {
        Some(entry) => format!("«{}», {side} процесса «{}»", entry.title, object.name),
        None => "Показатель удалён с карты".to_owned(),
    }
}

/// Процесс, в Результат которого добавляются выбранные значения.
fn choose_process(ui: &mut Ui, app: &mut PolygramApp, metrics: &[ExternalMetric]) {
    let processes: Vec<(String, String)> = app
        .canvas
        .objects
        .iter()
        .filter(|object| object.kind == NodeKind::Process)
        .map(|object| (object.id.clone(), object.name.clone()))
        .collect();
    let exists = |id: &String| processes.iter().any(|(process, _)| process == id);
    if app.sources.ui.process.as_ref().is_none_or(|id| !exists(id)) {
        let used = metrics
            .iter()
            .flat_map(|metric| &metric.bindings)
            .map(|binding| &binding.object);
        let guess = used
            .chain(&app.selected_objects)
            .find(|id| exists(id))
            .cloned();
        app.sources.ui.process = guess.or_else(|| {
            processes
                .first()
                .filter(|_| processes.len() == 1)
                .map(|(id, _)| id.clone())
        });
    }
    let chosen = &mut app.sources.ui.process;
    let name = processes
        .iter()
        .find(|(id, _)| Some(id) == chosen.as_ref())
        .map_or("Выберите процесс", |(_, name)| name);
    ui.scope(|ui| {
        let width = ui.available_width();
        let name = egui::RichText::new(name).font(style::regular(14.0));
        crate::app::controls::choice("source_process")
            .width(width)
            .truncate()
            .selected_text(name)
            .show_ui(ui, |ui| {
                for (id, name) in &processes {
                    crate::app::controls::option(ui, chosen, Some(id.clone()), name);
                }
            });
    });
}

impl PolygramApp {
    /// Создаёт Результат выбранного процесса и связывает его со значением сервиса.
    pub(super) fn show_on_map(
        &mut self,
        source: &str,
        metric: &ExternalMetric,
    ) -> Result<(), String> {
        let process = self
            .sources
            .ui
            .process
            .clone()
            .ok_or("Сначала выберите процесс, в котором показывать значение")?;
        let object = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == process)
            .ok_or("Этого процесса больше нет на карте")?;
        if object
            .requests
            .iter()
            .any(|entry| entry.title == metric.name || entry.name == metric.name)
        {
            return Err(format!(
                "В Запросе этого процесса уже есть «{}»",
                metric.name
            ));
        }
        let own = object
            .results
            .iter()
            .find(|entry| entry.title == metric.name)
            .map(|entry| entry.name.clone());
        let entry = match own {
            Some(entry) => {
                let (_, ix) = self
                    .engine
                    .find_entry(&process, &entry)
                    .map_err(|error| error.to_string())?;
                if !self.engine.hierarchy().object_metric(ix).formula.is_empty() {
                    return Err(format!(
                        "«{}» уже считает формула. Выберите другой процесс",
                        metric.name
                    ));
                }
                entry
            }
            None => {
                let mut draft = Draft::new(metric.kind);
                draft.name = metric.name.clone();
                draft.unit = metric.unit.clone();
                draft.from = From::Agent;
                self.save_metric(&MetricDialog {
                    object_id: process.clone(),
                    direction: Direction::Result,
                    entry_id: None,
                    draft,
                    error: None,
                })?
            }
        };
        let binding = MetricBinding {
            object: process,
            entry,
        };
        self.bind_service_value(source, &metric.id, binding)?;
        Ok(())
    }
}

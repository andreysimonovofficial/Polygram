//! «Отметить как результат»: сообщение Процесса становится отчётом и меняет факт показателя.

use std::collections::BTreeSet;

use egui::{Margin, RichText, Vec2};
use polygram_canvas::modal;
use polygram_core::{Command, Direction, EntryIx, MetricKind, MetricValue, Scope};

use super::{state::ChatWidget, style};
use crate::app::id::unique_id;
use crate::app::interaction::add_metric::parse_metric_value;
use crate::app::node_agents::{entry_owner, transferable_widgets};
use crate::app::{persistence, PolygramApp};

/// Окно выбора показателя для одного сообщения.
#[derive(Clone, Debug)]
pub struct ResultReport {
    pub process_id: String,
    pub message_index: usize,
    pub entry: Option<String>,
    pub value: String,
    pub error: Option<String>,
}

struct ResultMetric {
    id: String,
    title: String,
    unit: String,
    ix: EntryIx,
    kind: MetricKind,
    fact: MetricValue,
}

impl ResultMetric {
    fn shown(&self, value: &MetricValue) -> String {
        if value.is_null() {
            "нет значения".to_owned()
        } else {
            format!("{value} {}", self.unit).trim().to_owned()
        }
    }

    fn adds(&self) -> bool {
        matches!(
            self.kind,
            MetricKind::Number | MetricKind::Money | MetricKind::Percentage
        )
    }

    /// Новый факт: «+2» и «-1» меняют текущее число, значение без знака заменяет его.
    fn next_fact(&self, input: &str) -> Result<MetricValue, String> {
        let input = input.trim();
        if input.is_empty() {
            return Err("Введите значение".to_owned());
        }
        let signed = input.starts_with(['+', '-']);
        let parsed = if self.adds() {
            let number = input.trim_start_matches('+').replace(',', ".");
            parse_metric_value(&number, self.kind)
        } else {
            parse_metric_value(input, self.kind)
        };
        if parsed.is_null() {
            return Err(format!("Значение не подходит показателю «{}»", self.title));
        }
        if !(signed && self.adds()) {
            return Ok(parsed);
        }
        Ok(match (&self.fact, parsed) {
            (MetricValue::Number(old), MetricValue::Number(add)) => MetricValue::Number(old + add),
            (MetricValue::Money(old), MetricValue::Money(add)) => {
                MetricValue::Money(old.saturating_add(add))
            }
            (MetricValue::Percentage(old), MetricValue::Percentage(add)) => {
                MetricValue::Percentage(old + add)
            }
            (_, add) => add,
        })
    }
}

impl PolygramApp {
    pub(crate) fn open_result_report(&mut self, process_id: &str, message_index: usize) {
        // Единственный показатель выбирать незачем.
        let metrics = self.result_metrics(process_id);
        let entry = match metrics.as_slice() {
            [only] => Some(only.id.clone()),
            _ => None,
        };
        self.sidebar.result_report = Some(ResultReport {
            process_id: process_id.to_owned(),
            message_index,
            entry,
            value: String::new(),
            error: None,
        });
    }

    fn result_metrics(&self, process_id: &str) -> Vec<ResultMetric> {
        let hierarchy = self.engine.hierarchy();
        self.canvas
            .objects
            .iter()
            .find(|object| object.id == process_id)
            .into_iter()
            .flat_map(|object| &object.results)
            .map(|entry| {
                let ix = EntryIx(entry.ix);
                let definition = hierarchy.metric_def(hierarchy.object_metric(ix).metric_def);
                ResultMetric {
                    id: entry.name.clone(),
                    title: entry.title.clone(),
                    unit: definition.unit.clone(),
                    ix,
                    kind: definition.kind,
                    fact: self.engine.values().value[ix.idx()].clone(),
                }
            })
            .collect()
    }

    /// Меняет факт, помечает сообщение отчётом и показывает его процессам-потребителям.
    fn apply_result_report(&mut self, report: &ResultReport) -> Result<(), String> {
        let metrics = self.result_metrics(&report.process_id);
        let metric = metrics
            .iter()
            .find(|metric| Some(&metric.id) == report.entry.as_ref())
            .ok_or_else(|| "Выберите показатель".to_owned())?;
        let message = self
            .sidebar
            .chats
            .get(&report.process_id)
            .and_then(|messages| messages.get(report.message_index))
            .cloned()
            .ok_or_else(|| "Сообщение не найдено".to_owned())?;
        let fact = metric.next_fact(&report.value)?;
        let summary = format!(
            "Результат · {}: {} → {}",
            metric.title,
            metric.shown(&metric.fact),
            metric.shown(&fact)
        );
        let hierarchy = self.engine.hierarchy();
        let consumers: BTreeSet<String> = hierarchy
            .live_edges()
            .map(|edge| hierarchy.edge(edge))
            .filter(|edge| edge.from == metric.ix)
            .map(|edge| entry_owner(hierarchy, edge.to))
            .filter(|id| *id != report.process_id)
            .collect();
        self.engine
            .apply(
                Scope::Root,
                Command::SetValue {
                    object: report.process_id.clone(),
                    entry: metric.id.clone(),
                    value: fact,
                },
            )
            .map_err(|error| error.to_string())?;
        self.sync_canvas_from_engine();

        let status = ChatWidget::Status { text: summary };
        if let Some(message) = self
            .sidebar
            .chats
            .get_mut(&report.process_id)
            .and_then(|messages| messages.get_mut(report.message_index))
        {
            message.widgets.push(status.clone());
        }
        let source_name = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == report.process_id)
            .map_or_else(|| report.process_id.clone(), |object| object.name.clone());
        let mut widgets = transferable_widgets(message.widgets);
        widgets.push(status);
        for consumer in consumers {
            // Отчёт только показывается: ответ потребителя он не запускает.
            self.sidebar
                .append_report(&consumer, &report.process_id, &source_name, &message.text, &widgets);
        }
        persistence::save_now_result(self)
    }
}

impl super::SidebarState {
    fn append_report(
        &mut self,
        target_id: &str,
        source_id: &str,
        source_name: &str,
        text: &str,
        widgets: &[ChatWidget],
    ) {
        let event_id = unique_id(&format!("result-{source_id}-{target_id}"));
        self.append_routed_message_once(
            target_id,
            source_id,
            source_name,
            text.to_owned(),
            event_id.clone(),
            widgets.to_vec(),
            0,
        );
        if let Some(session_id) = self.session_of_event(target_id, &event_id) {
            self.finish_session(target_id, &session_id, super::sessions::SessionStatus::Done);
        }
    }
}

pub(super) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(mut report) = app.sidebar.result_report.clone() else {
        return;
    };
    let metrics = app.result_metrics(&report.process_id);
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut confirm = false;
    egui::Modal::new(egui::Id::new("result_report_window"))
        .backdrop_color(egui::Color32::from_black_alpha(modal::MODAL_OVERLAY_ALPHA))
        .frame(modal::modal_frame())
        .show(ctx, |ui| {
            ui.set_width(440.0);
            close |= modal::header(
                ui,
                "Отметить как результат",
                "Выберите показатель и новое значение",
                None,
            );
            egui::Frame::new()
                .inner_margin(Margin::symmetric(20, 8))
                .show(ui, |ui| {
                    ui.set_width(400.0);
                    if metrics.is_empty() {
                        ui.label("В «Результате» этого Процесса пока нет показателей.");
                        return;
                    }
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for metric in &metrics {
                            let selected = report.entry.as_ref() == Some(&metric.id);
                            let label =
                                format!("{} · {}", metric.title, metric.shown(&metric.fact));
                            if ui.radio(selected, label).clicked() {
                                report.entry = Some(metric.id.clone());
                                report.error = None;
                            }
                        }
                    });
                    ui.add_space(10.0);
                    let chosen = metrics
                        .iter()
                        .find(|metric| Some(&metric.id) == report.entry.as_ref());
                    let hint = match chosen.map(|metric| metric.kind) {
                        Some(MetricKind::Date | MetricKind::Deadline) => "31.12.2026",
                        Some(MetricKind::Binary) => "да или нет",
                        Some(MetricKind::Text) => "Текст",
                        Some(MetricKind::Duration) => "1:30",
                        _ => "+2 прибавит, 5 заменит",
                    };
                    let input = modal::input_field(
                        ui,
                        &mut report.value,
                        hint,
                        Vec2::new(400.0, 32.0),
                        false,
                        Margin::symmetric(10, 6),
                        false,
                    );
                    confirm |= input.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if let Some(error) = &report.error {
                        ui.add_space(4.0);
                        ui.label(RichText::new(error).color(style::LIVE_RED));
                    }
                    ui.add_space(8.0);
                });
            confirm |= modal::footer(ui);
        });
    if confirm && metrics.is_empty() {
        close = true;
    } else if confirm {
        match app.apply_result_report(&report) {
            Ok(()) => close = true,
            Err(error) => report.error = Some(error),
        }
    }
    app.sidebar.result_report = (!close).then_some(report);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{run_ui, test_app, viewport_input};
    use polygram_core::NodeKind;

    fn app_with_consumer(name: &str) -> (PolygramApp, std::path::PathBuf) {
        let (mut app, directory) = test_app(name);
        let object = |id: &str, x: i32| Command::AddObject {
            id: Some(id.to_owned()),
            name: format!("Процесс {id}"),
            kind: NodeKind::Process,
            author: None,
            at: Some([x, 10]),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        };
        let metric = |object: &str, dir, value| Command::AddMetricEntry {
            object: object.to_owned(),
            dir,
            id: Some("лиды".to_owned()),
            metric_def: "leads".to_owned(),
            name: "Лиды".to_owned(),
            value,
            required: MetricValue::Null,
            max: None,
            fact: MetricValue::Null,
        };
        app.apply_batch(vec![
            object("205", 10),
            object("206", 100),
            object("207", 200),
            Command::AddMetricDef {
                id: Some("leads".to_owned()),
                name: "Лиды".to_owned(),
                kind: MetricKind::Number,
                unit: String::new(),
                api: None,
            },
            metric("205", Direction::Result, MetricValue::Number(3.0)),
            metric("206", Direction::Request, MetricValue::Null),
            Command::Connect {
                from_object: "205".to_owned(),
                from_entry: "лиды".to_owned(),
                to_object: "206".to_owned(),
                to_entry: "лиды".to_owned(),
                throughput: 100.0,
            },
        ]);
        app.sidebar.append_message_once(
            "205",
            super::super::state::MessageRole::Agent,
            "Нашлись два клиента".to_owned(),
            "found".to_owned(),
        );
        (app, directory)
    }

    #[test]
    fn marked_message_changes_fact_and_is_visible_to_the_consumer() {
        let (mut app, directory) = app_with_consumer("result_report");
        app.open_result_report("205", 0);
        let mut report = app.sidebar.result_report.clone().expect("window is open");
        assert_eq!(report.entry.as_deref(), Some("лиды"));

        assert!(app.apply_result_report(&report).is_err());
        report.value = "много".to_owned();
        assert!(app.apply_result_report(&report).is_err());
        assert_eq!(app.result_metrics("205")[0].fact, MetricValue::Number(3.0));
        assert!(!app.sidebar.chats.contains_key("206"));

        report.value = "+2".to_owned();
        app.apply_result_report(&report).expect("apply report");
        assert_eq!(app.result_metrics("205")[0].fact, MetricValue::Number(5.0));
        let status = |widgets: &[ChatWidget]| {
            widgets
                .iter()
                .any(|widget| matches!(widget, ChatWidget::Status { text } if text.contains("3 → 5")))
        };
        assert!(status(&app.sidebar.chats["205"][0].widgets));
        let received = &app.sidebar.chats["206"][0];
        assert_eq!(received.text, "Нашлись два клиента");
        assert_eq!(received.source_id.as_deref(), Some("205"));
        assert!(status(&received.widgets));
        assert!(!app.sidebar.chats.contains_key("207"));
        assert!(!app.voice.text_target_active("206"));

        report.value = "4".to_owned();
        app.apply_result_report(&report).expect("replace fact");
        assert_eq!(app.result_metrics("205")[0].fact, MetricValue::Number(4.0));
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove report directory");
    }

    #[test]
    fn window_lists_every_result_metric() {
        let (mut app, directory) = app_with_consumer("result_report_window");
        app.open_result_report("205", 0);
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut found = false;
        for _ in 0..3 {
            let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            let output = run_ui(&context, input, |ctx| render(&mut app, ctx));
            found = output.shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text().contains("Лиды · 3"))
            });
        }
        assert!(found);
        assert!(app.sidebar.result_report.is_some());
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove report directory");
    }
}

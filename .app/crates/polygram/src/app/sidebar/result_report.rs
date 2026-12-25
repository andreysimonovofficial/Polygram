//! «Отметить как результат»: сообщение Процесса становится отчётом и меняет факты показателей.

use std::collections::{BTreeMap, BTreeSet};

use egui::{Margin, RichText};
use polygram_canvas::modal;
use polygram_core::{Command, Direction, EntryIx, MetricKind, MetricValue, Scope};

use super::{state::ChatWidget, style};
use crate::app::id::unique_id;
use crate::app::interaction::add_metric::{fields::render_value_row, parse_metric_value};
use crate::app::node_agents::{entry_owner, transferable_widgets};
use crate::app::{persistence, PolygramApp};

/// Окно значений для одного сообщения. Пустые строки показатели не меняют.
#[derive(Clone, Debug)]
pub struct ResultReport {
    pub process_id: String,
    pub message_index: usize,
    /// Введённое значение по имени показателя.
    pub values: BTreeMap<String, String>,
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
            // Процент уже содержит свой знак.
            let text = value.to_string();
            if text.ends_with(&self.unit) {
                text
            } else {
                format!("{text} {}", self.unit)
            }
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
        self.sidebar.result_report = Some(ResultReport {
            process_id: process_id.to_owned(),
            message_index,
            values: BTreeMap::new(),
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

    /// Меняет факты, помечает сообщение отчётом и показывает его процессам-потребителям.
    fn apply_result_report(&mut self, report: &ResultReport) -> Result<(), String> {
        let metrics = self.result_metrics(&report.process_id);
        // Сначала проверяются все строки: при ошибке в одной не меняется ни одна.
        let mut changes = Vec::new();
        for metric in &metrics {
            if let Some(input) = report.values.get(&metric.id) {
                if !input.trim().is_empty() {
                    changes.push((metric, metric.next_fact(input)?));
                }
            }
        }
        if changes.is_empty() {
            return Err("Введите хотя бы одно значение".to_owned());
        }
        let message = self
            .sidebar
            .chats
            .get(&report.process_id)
            .and_then(|messages| messages.get(report.message_index))
            .cloned()
            .ok_or_else(|| "Сообщение не найдено".to_owned())?;
        let hierarchy = self.engine.hierarchy();
        let mut statuses = Vec::new();
        // Потребитель видит только связанные с ним показатели.
        let mut consumers: BTreeMap<String, Vec<ChatWidget>> = BTreeMap::new();
        let mut commands = Vec::new();
        for (metric, fact) in changes {
            let status = ChatWidget::Status {
                text: format!(
                    "Результат · {}: {} → {}",
                    metric.title,
                    metric.shown(&metric.fact),
                    metric.shown(&fact)
                ),
            };
            let linked: BTreeSet<String> = hierarchy
                .live_edges()
                .map(|edge| hierarchy.edge(edge))
                .filter(|edge| edge.from == metric.ix)
                .map(|edge| entry_owner(hierarchy, edge.to))
                .filter(|id| *id != report.process_id)
                .collect();
            for consumer in linked {
                consumers.entry(consumer).or_default().push(status.clone());
            }
            statuses.push(status);
            commands.push(Command::SetValue {
                object: report.process_id.clone(),
                entry: metric.id.clone(),
                value: fact,
            });
        }
        let applied = self.engine.apply_batch(Scope::Root, commands);
        self.sync_canvas_from_engine();
        applied.map_err(|(_, error)| error.to_string())?;

        if let Some(message) = self
            .sidebar
            .chats
            .get_mut(&report.process_id)
            .and_then(|messages| messages.get_mut(report.message_index))
        {
            message.widgets.extend(statuses);
        }
        self.remember_claude_success(&report.process_id, message.claude.clone());
        let source_name = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == report.process_id)
            .map_or_else(|| report.process_id.clone(), |object| object.name.clone());
        let shared = transferable_widgets(message.widgets);
        for (consumer, statuses) in consumers {
            let widgets = [shared.clone(), statuses].concat();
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
            ui.set_width(540.0);
            close |= modal::header(
                ui,
                "Отметить как результат",
                "5 заменит значение, +2 прибавит. Пустая строка не изменится",
                None,
            );
            egui::Frame::new()
                .inner_margin(Margin {
                    left: 20,
                    top: 4,
                    right: 20,
                    bottom: 16,
                })
                .show(ui, |ui| {
                    if metrics.is_empty() {
                        ui.label("В «Результате» этого Процесса пока нет показателей.");
                        return;
                    }
                    egui::ScrollArea::vertical().max_height(352.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        for metric in &metrics {
                            let value = report.values.entry(metric.id.clone()).or_default();
                            // Имя и единица видны рядом, поэтому в подсказке только сам факт.
                            let hint = if metric.fact.is_null() {
                                "Значение".to_owned()
                            } else {
                                metric.fact.to_string()
                            };
                            let field = ui
                                .push_id(&metric.id, |ui| {
                                    render_value_row(
                                        ui,
                                        metric.kind,
                                        &metric.title,
                                        value,
                                        &hint,
                                        &metric.unit,
                                    )
                                })
                                .inner;
                            if field.changed() {
                                report.error = None;
                            }
                            confirm |= field.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter));
                            field.on_hover_text(format!("Сейчас: {}", metric.shown(&metric.fact)));
                        }
                    });
                    if let Some(error) = &report.error {
                        ui.add_space(8.0);
                        ui.label(RichText::new(error).color(style::LIVE_RED));
                    }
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
        app.apply_batch(vec![
            Command::AddMetricDef {
                id: Some("revenue".to_owned()),
                name: "Выручка".to_owned(),
                kind: MetricKind::Money,
                unit: "$".to_owned(),
                api: None,
            },
            Command::AddMetricEntry {
                object: "205".to_owned(),
                dir: Direction::Result,
                id: Some("выручка".to_owned()),
                metric_def: "revenue".to_owned(),
                name: "Выручка".to_owned(),
                value: MetricValue::Money(100),
                required: MetricValue::Null,
                max: None,
                fact: MetricValue::Null,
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
    fn marked_message_changes_facts_and_is_visible_to_the_consumer() {
        let (mut app, directory) = app_with_consumer("result_report");
        app.open_result_report("205", 0);
        let mut report = app.sidebar.result_report.clone().expect("window is open");
        let set = |report: &mut ResultReport, leads: &str, revenue: &str| {
            report.values.insert("лиды".to_owned(), leads.to_owned());
            report.values.insert("выручка".to_owned(), revenue.to_owned());
        };
        let facts = |app: &PolygramApp| {
            let metrics = app.result_metrics("205");
            metrics.into_iter().map(|metric| metric.fact).collect::<Vec<_>>()
        };

        assert!(app.apply_result_report(&report).is_err());
        // Ошибка во второй строке не даёт измениться и первой.
        set(&mut report, "+2", "много");
        assert!(app.apply_result_report(&report).is_err());
        assert_eq!(facts(&app), [MetricValue::Number(3.0), MetricValue::Money(100)]);
        assert!(!app.sidebar.chats.contains_key("206"));

        set(&mut report, "+2", "250");
        app.apply_result_report(&report).expect("apply report");
        assert_eq!(facts(&app), [MetricValue::Number(5.0), MetricValue::Money(250)]);
        let status = |widgets: &[ChatWidget], change: &str| {
            widgets
                .iter()
                .any(|widget| matches!(widget, ChatWidget::Status { text } if text.contains(change)))
        };
        assert!(status(&app.sidebar.chats["205"][0].widgets, "3 → 5"));
        assert!(status(&app.sidebar.chats["205"][0].widgets, "100 $ → 250 $"));
        let received = &app.sidebar.chats["206"][0];
        assert_eq!(received.text, "Нашлись два клиента");
        assert_eq!(received.source_id.as_deref(), Some("205"));
        assert!(status(&received.widgets, "3 → 5"));
        assert!(!status(&received.widgets, "Выручка"));
        assert!(!app.sidebar.chats.contains_key("207"));
        assert!(!app.voice.text_target_active("206"));

        // Пустая строка оставляет показатель прежним.
        set(&mut report, "4", " ");
        app.apply_result_report(&report).expect("replace fact");
        assert_eq!(facts(&app), [MetricValue::Number(4.0), MetricValue::Money(250)]);
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove report directory");
    }

    #[test]
    fn window_lists_every_result_metric() {
        let (mut app, directory) = app_with_consumer("result_report_window");
        app.open_result_report("205", 0);
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut shown = String::new();
        for _ in 0..3 {
            let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            let output = run_ui(&context, input, |ctx| render(&mut app, ctx));
            shown = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(format!("{}\n", text.galley.text())),
                    _ => None,
                })
                .collect();
        }
        for text in ["Лиды", "3", "Выручка", "100", "$"] {
            assert!(shown.lines().any(|line| line == text), "{text}: {shown}");
        }
        assert!(app.sidebar.result_report.is_some());
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove report directory");
    }
}

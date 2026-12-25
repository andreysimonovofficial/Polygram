//! Версионированные шаблоны: структура читается из манифеста, выполнение универсально.

use std::collections::{BTreeMap, BTreeSet};

use polygram_core::{
    Command, Direction, MetricKind, MetricValue, NodeKind, Scope, id_allocator::allocate_id,
};
use serde::Deserialize;
use serde_json::{Value as JsonValue, json};

use super::{ProcessBinding, ProductionKind, production_start_actions};
use crate::app::{
    PolygramApp, persistence,
    sidebar::state::{ChatAction, ChatActionKind, ChatWidget, NodeAgentConfig},
};

const CRYSTAL_MANIFEST: &str = include_str!("../../../../../templates/crystal_production.json");

#[derive(Debug, Deserialize)]
struct TemplateDefinition {
    schema_version: u32,
    id: String,
    version: u32,
    title: String,
    description: String,
    icon: String,
    requirements: TemplateRequirements,
    metrics: Vec<TemplateMetric>,
    processes: Vec<TemplateProcess>,
}

#[derive(Debug, Deserialize)]
struct TemplateRequirements {
    #[serde(default)]
    image_generation: bool,
    #[serde(default)]
    local_folder: bool,
}

#[derive(Debug, Deserialize)]
struct TemplateMetric {
    id: String,
    name: String,
    unit: String,
}

#[derive(Debug, Deserialize)]
struct TemplateProcess {
    key: String,
    kind: String,
    name: String,
    description: String,
    icon: String,
    at: [i32; 2],
    input: Option<TemplateInput>,
    result: TemplateResult,
}

#[derive(Debug, Deserialize)]
struct TemplateInput {
    process: String,
    metric: String,
    plan: f64,
    description: String,
}

#[derive(Debug, Deserialize)]
struct TemplateResult {
    metric: String,
    description: String,
}

impl TemplateDefinition {
    fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err(format!(
                "Неподдерживаемая версия манифеста шаблона: {}",
                self.schema_version
            ));
        }
        if self.id.trim().is_empty()
            || self.title.trim().is_empty()
            || self.description.trim().is_empty()
            || self.icon.trim().is_empty()
            || self.version == 0
        {
            return Err(
                "Шаблон должен содержать ID, название, описание, иконку и положительную версию."
                    .to_owned(),
            );
        }
        if self.processes.is_empty() {
            return Err("Шаблон должен содержать хотя бы один Процесс.".to_owned());
        }
        let metric_ids: BTreeSet<&str> = self
            .metrics
            .iter()
            .map(|metric| metric.id.as_str())
            .collect();
        if metric_ids.len() != self.metrics.len() {
            return Err("ID Показателей шаблона должны быть уникальны.".to_owned());
        }
        let process_keys: BTreeSet<&str> = self
            .processes
            .iter()
            .map(|process| process.key.as_str())
            .collect();
        if process_keys.len() != self.processes.len() {
            return Err("Ключи Процессов шаблона должны быть уникальны.".to_owned());
        }
        let mut available_results = BTreeSet::new();
        for process in &self.processes {
            production_kind(&process.kind)?;
            if process.name.trim().is_empty()
                || process.description.trim().is_empty()
                || process.icon.trim().is_empty()
            {
                return Err(format!(
                    "Процесс {} должен содержать название, иконку и описание.",
                    process.key
                ));
            }
            if !metric_ids.contains(process.result.metric.as_str()) {
                return Err(format!(
                    "Показатель {} не объявлен в шаблоне",
                    process.result.metric
                ));
            }
            if let Some(input) = &process.input {
                if !available_results.contains(&(input.process.as_str(), input.metric.as_str())) {
                    return Err(format!(
                        "Вход {}:{} Процесса {} должен ссылаться на Результат предыдущего Процесса",
                        input.process, input.metric, process.key
                    ));
                }
                if !input.plan.is_finite() || input.plan < 0.0 {
                    return Err(format!(
                        "Некорректный План Запроса Процесса {}",
                        process.key
                    ));
                }
            }
            available_results.insert((process.key.as_str(), process.result.metric.as_str()));
        }
        Ok(())
    }
}

impl PolygramApp {
    pub(crate) fn apply_template(&mut self, template_id: &str) -> Result<JsonValue, String> {
        let manifest = match template_id {
            "crystal_production" => CRYSTAL_MANIFEST,
            _ => {
                return Err(format!(
                    "Неизвестный шаблон: {template_id}. Доступен crystal_production."
                ));
            }
        };
        self.apply_template_document(manifest)
    }

    /// Общий путь применения манифеста; файловый/USB-загрузчик использует его же позднее.
    pub(crate) fn apply_template_document(&mut self, manifest: &str) -> Result<JsonValue, String> {
        let template: TemplateDefinition = serde_json::from_str(manifest)
            .map_err(|error| format!("Некорректный JSON-манифест шаблона: {error}"))?;
        template.validate()?;
        let mut ids: Vec<String> = self
            .canvas
            .objects
            .iter()
            .map(|object| object.id.clone())
            .collect();
        let mut next_id = || {
            let id = allocate_id(&ids);
            ids.push(id.clone());
            id
        };
        let enterprise_id = next_id();
        let process_ids: BTreeMap<String, String> = template
            .processes
            .iter()
            .map(|process| (process.key.clone(), next_id()))
            .collect();
        let mut commands = Vec::new();
        for metric in &template.metrics {
            if self.engine.find_metric_def(&metric.id).is_err() {
                commands.push(Command::AddMetricDef {
                    id: Some(metric.id.clone()),
                    name: metric.name.clone(),
                    kind: MetricKind::Number,
                    unit: metric.unit.clone(),
                    api: None,
                });
            } else {
                let definition = self
                    .engine
                    .find_metric_def(&metric.id)
                    .map_err(|error| error.to_string())?;
                if self.engine.hierarchy().metric_def(definition).kind != MetricKind::Number {
                    return Err(format!(
                        "Существующий Показатель {} имеет другой тип",
                        metric.id
                    ));
                }
            }
        }
        commands.extend([
            Command::AddObject {
                id: Some(enterprise_id.clone()),
                name: template.title.clone(),
                kind: NodeKind::Department,
                author: None,
                at: Some([0, 0]),
                parent: None,
                direction: None,
                icon: Some(template.icon.clone()),
                description: None,
            },
            Command::SetObjectDescription {
                object: enterprise_id.clone(),
                description: template.description.clone(),
            },
        ]);
        for process in &template.processes {
            let process_id = &process_ids[&process.key];
            commands.extend([
                Command::AddObject {
                    id: Some(process_id.clone()),
                    name: process.name.clone(),
                    kind: NodeKind::Process,
                    author: None,
                    at: Some(process.at),
                    parent: Some(enterprise_id.clone()),
                    direction: None,
                    icon: Some(process.icon.clone()),
                    description: None,
                },
                Command::SetObjectDescription {
                    object: process_id.clone(),
                    description: process.description.clone(),
                },
            ]);
            if let Some(input) = &process.input {
                commands.extend(metric_commands(
                    process_id,
                    Direction::Request,
                    &input.metric,
                    MetricValue::Null,
                    MetricValue::Number(input.plan),
                    &input.description,
                ));
            }
            commands.extend(metric_commands(
                process_id,
                Direction::Result,
                &process.result.metric,
                MetricValue::Number(0.0),
                MetricValue::Null,
                &process.result.description,
            ));
        }
        for process in &template.processes {
            if let Some(input) = &process.input {
                commands.push(Command::Connect {
                    from_object: process_ids[&input.process].clone(),
                    from_entry: input.metric.clone(),
                    to_object: process_ids[&process.key].clone(),
                    to_entry: input.metric.clone(),
                    throughput: 100.0,
                });
            }
        }
        self.engine
            .apply_batch(Scope::Root, commands)
            .map_err(|error| {
                format!(
                    "Не удалось применить шаблон на команде {}: {}",
                    error.0 + 1,
                    error.1
                )
            })?;

        // Шаблон создаёт производство, которое работает само: его исполняют агенты.
        for id in process_ids.values().chain([&enterprise_id]) {
            self.sidebar.set_node_config(id, NodeAgentConfig::default());
        }
        for process in &template.processes {
            let process_id = process_ids[&process.key].clone();
            self.production.data.bindings.insert(
                process_id.clone(),
                ProcessBinding {
                    kind: production_kind(&process.kind)?,
                    enterprise_id: enterprise_id.clone(),
                    output_entry: process.result.metric.clone(),
                    input_process: process
                        .input
                        .as_ref()
                        .map(|input| process_ids[&input.process].clone()),
                    input_result_entry: process.input.as_ref().map(|input| input.metric.clone()),
                },
            );
        }
        self.production.data.paused.insert(enterprise_id.clone());
        self.sync_canvas_from_engine();
        self.focus_and_select(&enterprise_id);
        let mut widgets = production_start_actions(&enterprise_id);
        if template.requirements.local_folder {
            widgets.push(ChatWidget::Actions {
                actions: vec![ChatAction {
                    id: format!("choose-folder:{enterprise_id}"),
                    label: "Выбрать папку".to_owned(),
                    kind: ChatActionKind::ChooseFolder {
                        enterprise_id: enterprise_id.clone(),
                    },
                }],
            });
        }
        self.append_agent_chat(
            &enterprise_id,
            format!("Предприятие «{}» создано и находится на паузе. Можно провести экскурсию или настроить запуск.", template.title),
            "template-created",
            widgets,
        );
        self.append_agent_chat(
            "agent-poly",
            format!(
                "Шаблон {} v{} применён: создано Предприятие #{}.",
                template.id, template.version, enterprise_id
            ),
            "template-poly",
            Vec::new(),
        );
        persistence::save_now(self);
        let process_json: serde_json::Map<String, JsonValue> = process_ids
            .iter()
            .map(|(key, id)| (key.clone(), JsonValue::String(id.clone())))
            .collect();
        Ok(json!({
            "template_id": template.id,
            "template_version": template.version,
            "enterprise_id": enterprise_id,
            "processes": process_json,
            "requirements": {
                "image_generation": template.requirements.image_generation,
                "local_folder": template.requirements.local_folder,
            },
            "paused": true,
            "next_actions": ["tour", "choose_folder", "start"],
            "saved": true,
        }))
    }
}

fn production_kind(value: &str) -> Result<ProductionKind, String> {
    match value {
        "crystal_mining" => Ok(ProductionKind::CrystalMining),
        "crystal_packaging" => Ok(ProductionKind::CrystalPackaging),
        "crystal_storage" => Ok(ProductionKind::CrystalStorage),
        _ => Err(format!("Неизвестный вид выполнения Процесса: {value}")),
    }
}

fn metric_commands(
    process_id: &str,
    direction: Direction,
    entry: &str,
    value: MetricValue,
    required: MetricValue,
    description: &str,
) -> Vec<Command> {
    vec![
        Command::AddMetricEntry {
            object: process_id.to_owned(),
            dir: direction,
            id: Some(entry.to_owned()),
            metric_def: entry.to_owned(),
            name: entry.to_owned(),
            value,
            required,
            max: None,
            fact: MetricValue::Null,
        },
        Command::SetEntryDescription {
            object: process_id.to_owned(),
            entry: entry.to_owned(),
            direction,
            description: description.to_owned(),
        },
    ]
}

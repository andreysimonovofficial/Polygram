//! Канонический список показателей холста и их активных привязок к источникам.

use std::collections::{HashMap, HashSet};

use polygram_core::{geometry::Geometry, Direction, Engine, EntryIx, MetricKind, NodeKind};

use super::model::{MetricBinding, SourceRegistry};

/// Показатель Polygram, который может получать значение из внешнего источника.
#[derive(Clone, Debug)]
pub(crate) struct LocalTarget {
    pub binding: MetricBinding,
    /// Полная подпись для существующего выпадающего списка привязок.
    pub label: String,
    /// Отображаемое название конкретной записи.
    pub title: String,
    /// Путь по Отделам и Процессу с указанием Запроса или Результата.
    pub location: String,
    /// Иконка в общем обозначении типов показателей.
    pub icon: String,
    entry_ix: EntryIx,
}

/// Все записи Процессов ровно один раз, включая невидимую область холста.
pub(crate) fn local_targets(engine: &Engine, geometry: &Geometry) -> Vec<LocalTarget> {
    let objects_by_id: HashMap<&str, _> = geometry
        .objects
        .iter()
        .map(|object| (object.id.as_str(), object))
        .collect();
    let mut seen = HashSet::new();
    let mut targets = Vec::new();

    for object in geometry
        .objects
        .iter()
        .filter(|object| object.kind == NodeKind::Process)
    {
        for (direction, entries) in [
            (Direction::Request, &object.requests),
            (Direction::Result, &object.results),
        ] {
            for entry in entries {
                let Ok((_, entry_ix)) = engine.find_entry(&object.id, &entry.name) else {
                    continue;
                };
                if !seen.insert(entry_ix) {
                    continue;
                }
                let definition_ix = engine.hierarchy().object_metric(entry_ix).metric_def;
                let kind = engine.hierarchy().metric_def(definition_ix).kind;
                let direction_label = match direction {
                    Direction::Request => "Запрос",
                    Direction::Result => "Результат",
                };
                let location = format!(
                    "{} · {direction_label}",
                    object_path(&objects_by_id, &object.id)
                );
                targets.push(LocalTarget {
                    binding: MetricBinding {
                        object: object.id.clone(),
                        entry: entry.name.clone(),
                    },
                    label: format!("{location} / {}", entry.title),
                    title: entry.title.clone(),
                    location,
                    icon: metric_icon(kind).to_owned(),
                    entry_ix,
                });
            }
        }
    }
    targets
}

/// Показатели без единой привязки у активного источника.
pub(crate) fn awaiting_targets(
    engine: &Engine,
    geometry: &Geometry,
    registry: &SourceRegistry,
) -> Vec<LocalTarget> {
    let bound = active_binding_entries(engine, registry);
    local_targets(engine, geometry)
        .into_iter()
        .filter(|target| !bound.contains(&target.entry_ix))
        .collect()
}

fn active_binding_entries(engine: &Engine, registry: &SourceRegistry) -> HashSet<EntryIx> {
    let mut bound = HashSet::new();
    for source in registry
        .sources()
        .iter()
        .filter(|source| source.enabled && !source.deleted)
    {
        for metric in &source.metrics {
            for binding in &metric.bindings {
                if let Ok((_, entry_ix)) = engine.find_entry(&binding.object, &binding.entry) {
                    bound.insert(entry_ix);
                }
            }
        }
    }
    bound
}

fn object_path(
    objects_by_id: &HashMap<&str, &polygram_core::geometry::ObjectGeom>,
    object_id: &str,
) -> String {
    let mut names = Vec::new();
    let mut current = Some(object_id);
    let mut visited = HashSet::new();
    while let Some(id) = current {
        if !visited.insert(id) {
            break;
        }
        let Some(object) = objects_by_id.get(id) else {
            break;
        };
        names.push(if object.name.trim().is_empty() {
            object.id.clone()
        } else {
            object.name.clone()
        });
        current = object.parent.as_deref();
    }
    names.reverse();
    names.join(" → ")
}

fn metric_icon(kind: MetricKind) -> &'static str {
    match kind {
        MetricKind::Money => "money",
        MetricKind::Text => "text",
        MetricKind::Date | MetricKind::Deadline => "date",
        MetricKind::Binary => "binary",
        _ => "number",
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use polygram_core::{Command, MetricValue, Scope};

    use super::*;
    use crate::app::sources::model::{FetchedMetric, SourceConfig};

    fn engine_with_metrics() -> Engine {
        let mut engine = Engine::new();
        engine
            .apply_batch(
                Scope::Root,
                vec![
                    Command::AddObject {
                        id: Some("media".into()),
                        name: "Медиа".into(),
                        kind: NodeKind::Department,
                        author: None,
                        at: None,
                        parent: None,
                        direction: None,
                        icon: None,
                        description: None,
                    },
                    Command::AddObject {
                        id: Some("youtube".into()),
                        name: "YouTube".into(),
                        kind: NodeKind::Process,
                        author: None,
                        at: None,
                        parent: Some("media".into()),
                        direction: None,
                        icon: None,
                        description: None,
                    },
                    Command::AddMetricDef {
                        id: Some("views_def".into()),
                        name: "Просмотры".into(),
                        kind: MetricKind::Number,
                        unit: "просмотров".into(),
                        api: None,
                    },
                    Command::AddMetricEntry {
                        object: "youtube".into(),
                        dir: Direction::Result,
                        id: Some("views".into()),
                        metric_def: "views_def".into(),
                        name: "Просмотры".into(),
                        value: MetricValue::Null,
                        required: MetricValue::Null,
                        max: None,
                        fact: MetricValue::Null,
                    },
                    Command::AddMetricEntry {
                        object: "youtube".into(),
                        dir: Direction::Request,
                        id: Some("required_views".into()),
                        metric_def: "views_def".into(),
                        name: "Нужные просмотры".into(),
                        value: MetricValue::Null,
                        required: MetricValue::Null,
                        max: None,
                        fact: MetricValue::Null,
                    },
                ],
            )
            .expect("create test canvas");
        engine
    }

    fn source_with_binding(binding: MetricBinding) -> SourceConfig {
        let mut source = SourceConfig::new();
        source.name = "Внешний API".into();
        source.apply_fetch(
            &[FetchedMetric {
                path: "$.views".into(),
                name: "views".into(),
                value: serde_json::json!(42),
            }],
            true,
            Utc::now(),
        );
        source.metrics[0].bindings.push(binding);
        source
    }

    #[test]
    fn process_targets_have_hierarchy_and_no_container_duplicates() {
        let engine = engine_with_metrics();
        let targets = local_targets(&engine, &engine.geometry());

        assert_eq!(targets.len(), 2);
        assert!(targets.iter().any(|target| {
            target.title == "Просмотры"
                && target.location == "Медиа → YouTube · Результат"
                && target.binding.object == "youtube"
        }));
        assert!(targets
            .iter()
            .any(|target| target.location == "Медиа → YouTube · Запрос"));
    }

    #[test]
    fn awaiting_targets_resolve_container_bindings_and_ignore_disabled_sources() {
        let engine = engine_with_metrics();
        let geometry = engine.geometry();
        let result_container = geometry
            .objects
            .iter()
            .find(|object| object.kind == NodeKind::Container && !object.results.is_empty())
            .expect("result container");
        let mut registry = SourceRegistry::default();

        let active = source_with_binding(MetricBinding {
            object: result_container.id.clone(),
            entry: "views".into(),
        });
        let active_id = active.id.clone();
        registry.add_source(active);
        let mut deleted = source_with_binding(MetricBinding {
            object: "youtube".into(),
            entry: "required_views".into(),
        });
        deleted.deleted = true;
        deleted.enabled = false;
        let deleted_id = deleted.id.clone();
        registry.add_source(deleted);

        let awaiting = awaiting_targets(&engine, &geometry, &registry);
        assert_eq!(awaiting.len(), 1);
        assert_eq!(awaiting[0].binding.entry, "required_views");

        registry.set_deleted(&deleted_id, false);
        assert!(awaiting_targets(&engine, &geometry, &registry).is_empty());

        registry.set_deleted(&active_id, true);
        let awaiting = awaiting_targets(&engine, &geometry, &registry);
        assert_eq!(awaiting.len(), 1);
        assert_eq!(awaiting[0].binding.entry, "views");
    }

    #[test]
    fn renaming_process_and_metric_preserves_binding_identity() {
        let mut engine = engine_with_metrics();
        let mut registry = SourceRegistry::default();
        registry.add_source(source_with_binding(MetricBinding {
            object: "youtube".into(),
            entry: "views".into(),
        }));
        engine
            .apply_batch(
                Scope::Root,
                vec![
                    Command::RenameObject {
                        object: "youtube".into(),
                        name: "Канал".into(),
                    },
                    Command::RenameMetricEntry {
                        object: "youtube".into(),
                        entry: "views".into(),
                        name: "Все просмотры".into(),
                    },
                ],
            )
            .expect("rename bound target");

        let geometry = engine.geometry();
        let awaiting = awaiting_targets(&engine, &geometry, &registry);
        assert_eq!(awaiting.len(), 1);
        assert_eq!(awaiting[0].binding.entry, "required_views");
        let targets = local_targets(&engine, &geometry);
        assert!(targets.iter().any(|target| {
            target.binding.entry == "views"
                && target.title == "Все просмотры"
                && target.location == "Медиа → Канал · Результат"
        }));
    }

    #[test]
    fn source_error_does_not_turn_binding_into_awaiting() {
        let engine = engine_with_metrics();
        let geometry = engine.geometry();
        let mut registry = SourceRegistry::default();
        let mut source = source_with_binding(MetricBinding {
            object: "youtube".into(),
            entry: "views".into(),
        });
        source.last_error = Some("network unavailable".into());
        registry.add_source(source);

        let awaiting = awaiting_targets(&engine, &geometry, &registry);
        assert_eq!(awaiting.len(), 1);
        assert_eq!(awaiting[0].binding.entry, "required_views");
    }
}

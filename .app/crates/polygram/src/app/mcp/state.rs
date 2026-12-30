//! Санитизированные представления живого состояния для MCP-клиентов.

use polygram_core::geometry::EntryGeom;
use polygram_core::{EntryIx, Hierarchy, MetricValue, NodeKind};
use serde_json::{json, Value as JsonValue};

use super::super::sources::model::SourceConfig;
use super::super::PolygramApp;

/// Возвращает иерархию и значения со стабильными внешними идентификаторами.
pub fn workspace(app: &PolygramApp) -> JsonValue {
    let published = app.published();
    let objects = published
        .geometry
        .objects
        .iter()
        .filter(|object| matches!(object.kind, NodeKind::Department | NodeKind::Process))
        .map(|object| {
            let config = app.sidebar.node_config(&object.id);
            let target_kind = match object.kind {
                NodeKind::Department => crate::app::sidebar::model::SidebarTargetKind::Department,
                NodeKind::Process => crate::app::sidebar::model::SidebarTargetKind::Process,
                _ => unreachable!(),
            };
            let effective = app.voice.node_text_config(target_kind, &config.model);
            json!({
                "id": object.id,
                "name": object.name,
                "kind": object.kind,
                "description": object.description,
                "parent_id": object.parent,
                "entity": config.entity,
                "claude": config.claude.enabled,
                "accepts_calls": !config.calls_off,
                "model_override": config.model,
                "effective_model": effective.config.model,
                "model_provider": effective.config.provider,
                "at": [object.rect.x, object.rect.y],
                "requests": object.requests.iter().map(|entry| entry_json(app, &object.id, entry)).collect::<Vec<_>>(),
                "results": object.results.iter().map(|entry| entry_json(app, &object.id, entry)).collect::<Vec<_>>(),
            })
        })
        .collect::<Vec<_>>();
    let edges = app
        .engine
        .hierarchy()
        .live_edges()
        .map(|edge_ix| {
            let edge = app.engine.hierarchy().edge(edge_ix);
            json!({
                "from_object": entry_owner(app.engine.hierarchy(), edge.from),
                "from_entry": app.engine.hierarchy().object_metric(edge.from).ext_id,
                "to_object": entry_owner(app.engine.hierarchy(), edge.to),
                "to_entry": app.engine.hierarchy().object_metric(edge.to).ext_id,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "rev": published.rev,
        "objects": objects,
        "edges": edges,
        "node_models": {
            "application": app.voice.text_model(),
            "departments": app.voice.node_type_model(crate::app::sidebar::model::SidebarTargetKind::Department),
            "processes": app.voice.node_type_model(crate::app::sidebar::model::SidebarTargetKind::Process),
        },
        "sources": app.sources.registry().sources().iter().map(|source| source_json(app, source)).collect::<Vec<_>>(),
        "execution": app.execution_status(None),
    })
}

/// Возвращает источник без токена, тела запроса и истории наблюдений.
pub fn source_json(app: &PolygramApp, source: &SourceConfig) -> JsonValue {
    json!({
        "id": source.id,
        "name": source.name,
        "icon": source.icon,
        "url": super::super::sources::model::redact_url_secrets(&source.url),
        "method": source.method,
        "has_body": !source.body.trim().is_empty(),
        "auth_mode": source.auth_mode,
        "auth_header": source.auth_header,
        "auth_query": source.auth_query,
        "oauth_client_id": source.oauth_client_id,
        "oauth_scope": source.oauth_scope,
        "has_auth_token": !source.auth_token.is_empty() || !source.auth_secret_ref.is_empty(),
        "refresh_mode": source.refresh_mode,
        "refresh_interval_secs": source.refresh_interval_secs,
        "enabled": source.enabled,
        "deleted": source.deleted,
        "in_flight": app.sources.is_in_flight(&source.id),
        "oauth_authorization_pending": app
            .sources
            .oauth_authorization_status(&source.id)
            .is_some_and(|status| status.pending),
        "last_sync": source.last_sync,
        "last_attempt": source.last_attempt,
        "last_error": source.last_error,
        "metrics": source.metrics.iter().map(|metric| json!({
            "id": metric.id,
            "name": metric.name,
            "icon": metric.icon,
            "path": metric.path,
            "kind": metric.kind,
            "unit": metric.unit,
            "scale": metric.scale,
            "value": with_zone(&metric.value),
            "updated_at": metric.updated_at,
            // Показатель могли удалить с карты: такая привязка никуда не ведёт.
            "bindings": metric.bindings.iter().filter(|binding| app.engine.find_entry(&binding.object, &binding.entry).is_ok()).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// Дата и срок хранят местные часы; агент получает их с настоящим часовым поясом.
fn with_zone(value: &MetricValue) -> JsonValue {
    if let MetricValue::Repeat(repeat) = value {
        let next = repeat
            .next
            .naive_utc()
            .and_local_timezone(chrono::Local)
            .earliest();
        return json!({ "type": "Repeat", "value": repeat.to_string(), "next": next.map(|moment| moment.to_rfc3339()) });
    }
    let mut json = json!(value);
    if let MetricValue::Date(clock) | MetricValue::Deadline(clock) = value {
        if let Some(moment) = clock
            .naive_utc()
            .and_local_timezone(chrono::Local)
            .earliest()
        {
            json["value"] = json!(moment.to_rfc3339());
        }
    }
    json
}

fn entry_json(app: &PolygramApp, object_id: &str, entry: &EntryGeom) -> JsonValue {
    let entry_ix = EntryIx(entry.ix);
    let hierarchy = app.engine.hierarchy();
    let metadata = hierarchy.object_metric(entry_ix);
    let definition = hierarchy.metric_def(metadata.metric_def);
    let values = app.engine.values();
    let status = values.status[entry_ix.idx()];
    json!({
        "id": metadata.ext_id,
        "name": entry.title,
        "description": entry.description,
        "metric_def_id": definition.ext_id,
        "kind": definition.kind,
        "unit": definition.unit,
        "direction": metadata.direction,
        "value": with_zone(&values.value[entry_ix.idx()]),
        "supplied": with_zone(&values.supplied[entry_ix.idx()]),
        "required": with_zone(&values.required[entry_ix.idx()]),
        "max": values.max[entry_ix.idx()].as_ref().map(with_zone),
        "fact": with_zone(&values.fact[entry_ix.idx()]),
        "status": status,
        "status_text": status.label_ru(metadata.direction),
        "connected": hierarchy.has_edges(entry_ix),
        "formula": (!metadata.formula.is_empty()).then(|| app.engine.show_formula(object_id, &metadata.formula)),
    })
}

fn entry_owner(hierarchy: &Hierarchy, entry_ix: EntryIx) -> String {
    let mut object_ix = hierarchy.object_metric(entry_ix).object;
    loop {
        let object = hierarchy.object(object_ix);
        if matches!(object.kind, NodeKind::Department | NodeKind::Process) {
            return object.id.clone();
        }
        match object.parent {
            Some(parent) => object_ix = parent,
            None => return object.id.clone(),
        }
    }
}

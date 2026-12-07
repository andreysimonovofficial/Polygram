//! Санитизированные представления живого состояния для MCP-клиентов.

use polygram_core::geometry::EntryGeom;
use polygram_core::{EntryIx, Hierarchy, NodeKind};
use serde_json::{Value as JsonValue, json};

use super::super::PolygramApp;
use super::super::sources::model::SourceConfig;

/// Возвращает иерархию и значения со стабильными внешними идентификаторами.
pub fn workspace(app: &PolygramApp) -> JsonValue {
    let published = app.published();
    let objects = published
        .geometry
        .objects
        .iter()
        .filter(|object| matches!(object.kind, NodeKind::Department | NodeKind::Process))
        .map(|object| {
            json!({
                "id": object.id,
                "name": object.name,
                "kind": object.kind,
                "parent_id": object.parent,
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
                "throughput": edge.throughput,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "rev": published.rev,
        "objects": objects,
        "edges": edges,
        "sources": app.sources.registry().sources().iter().map(|source| source_json(app, source)).collect::<Vec<_>>(),
    })
}

/// Возвращает источник без токена, тела запроса и истории наблюдений.
pub fn source_json(app: &PolygramApp, source: &SourceConfig) -> JsonValue {
    json!({
        "id": source.id,
        "name": source.name,
        "icon": source.icon,
        "url": source.url,
        "method": source.method,
        "has_body": !source.body.trim().is_empty(),
        "auth_mode": source.auth_mode,
        "auth_header": source.auth_header,
        "has_auth_token": !source.auth_token.is_empty(),
        "refresh_mode": source.refresh_mode,
        "refresh_interval_secs": source.refresh_interval_secs,
        "enabled": source.enabled,
        "deleted": source.deleted,
        "in_flight": app.sources.is_in_flight(&source.id),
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
            "value": metric.value,
            "updated_at": metric.updated_at,
            "bindings": metric.bindings,
        })).collect::<Vec<_>>(),
    })
}

fn entry_json(app: &PolygramApp, object_id: &str, entry: &EntryGeom) -> JsonValue {
    let Ok((_, entry_ix)) = app.engine.find_entry(object_id, &entry.name) else {
        return json!({ "id": entry.name, "error": "entry metadata unavailable" });
    };
    let hierarchy = app.engine.hierarchy();
    let metadata = hierarchy.object_metric(entry_ix);
    let definition = hierarchy.metric_def(metadata.metric_def);
    let values = app.engine.values();
    let status = values.status[entry_ix.idx()];
    json!({
        "id": metadata.ext_id,
        "name": definition.name,
        "metric_def_id": definition.ext_id,
        "kind": definition.kind,
        "unit": definition.unit,
        "direction": metadata.direction,
        "value": values.value[entry_ix.idx()],
        "supplied": values.supplied[entry_ix.idx()],
        "required": values.required[entry_ix.idx()],
        "max": values.max[entry_ix.idx()],
        "fact": values.fact[entry_ix.idx()],
        "status": status,
        "status_text": status.label_ru(metadata.direction),
        "connected": hierarchy.has_edges(entry_ix),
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

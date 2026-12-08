//! Проверенные команды MCP поверх существующего журнала, источников и сохранения.

use polygram_core::{Command, Direction, MetricKind, MetricValue, NodeKind, Scope};
use serde_json::{Value as JsonValue, json};

use super::state;
use crate::app::PolygramApp;
use crate::app::persistence;
use crate::app::sources::model::{
    AuthMode, HttpMethod, MetricBinding, RefreshMode, SourceConfig, unique_id,
};

/// Исполняет один запрос в UI-потоке и не раскрывает секреты в ответах.
pub fn execute(
    app: &mut PolygramApp,
    method: &str,
    params: JsonValue,
) -> Result<JsonValue, String> {
    match method {
        "get_workspace" => Ok(state::workspace(app)),
        "list_sources" => Ok(json!({
            "sources": app.sources.registry().sources().iter().map(|source| state::source_json(app, source)).collect::<Vec<_>>()
        })),
        "get_source" => {
            let source_id = required_str(&params, "source_id")?;
            let source = app
                .sources
                .registry()
                .get(source_id)
                .ok_or_else(|| format!("Source not found: {source_id}"))?;
            Ok(state::source_json(app, source))
        }
        "create_object" => create_object(app, &params),
        "add_metric" => add_metric(app, &params),
        "connect_metrics" => connect_metrics(app, &params),
        "add_source" => add_source(app, &params),
        "update_source" => update_source(app, &params),
        "refresh_source" => refresh_source(app, &params),
        "bind_source_metric" => bind_source_metric(app, &params),
        "save_workspace" => {
            persistence::save_now_result(app)?;
            Ok(json!({ "saved": true }))
        }
        _ => Err(format!("Unknown Polygram command: {method}")),
    }
}

fn create_object(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let name = required_str(params, "name")?.trim().to_owned();
    if name.is_empty() {
        return Err("Object name must not be empty".to_owned());
    }
    let kind = match required_str(params, "kind")? {
        "department" => NodeKind::Department,
        "process" => NodeKind::Process,
        other => return Err(format!("Unsupported object kind: {other}")),
    };
    let id = optional_str(params, "id")?.unwrap_or_else(|| unique_id("object"));
    if app.engine.hierarchy().find_object(&id).is_some() {
        return Err(format!("Object already exists: {id}"));
    }
    let parent = optional_str(params, "parent_id")?;
    if let Some(parent_id) = &parent {
        let parent_ix = app
            .engine
            .find_object(parent_id)
            .map_err(|error| error.to_string())?;
        if app.engine.hierarchy().object(parent_ix).kind != NodeKind::Department {
            return Err("Only a Department can be a parent in this MCP scenario".to_owned());
        }
    }
    let at = params
        .get("at")
        .filter(|value| !value.is_null())
        .map(|value| serde_json::from_value::<[i32; 2]>(value.clone()))
        .transpose()
        .map_err(|error| format!("Invalid object position: {error}"))?;
    let applied = app
        .engine
        .apply(
            Scope::Root,
            Command::AddObject {
                id: Some(id.clone()),
                name: name.clone(),
                kind,
                author: Some("mcp".to_owned()),
                at,
                parent: parent.clone(),
                direction: None,
            },
        )
        .map_err(|error| error.to_string())?;
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)?;
    let created_id = applied.created.clone().unwrap_or(id);
    app.camera_navigation.focus_created(created_id.clone());
    Ok(json!({
        "id": created_id,
        "name": name,
        "kind": kind,
        "parent_id": parent,
        "at": applied.at,
        "saved": true,
    }))
}

fn add_metric(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_id = required_str(params, "object_id")?;
    let object_ix = app
        .engine
        .find_object(object_id)
        .map_err(|error| error.to_string())?;
    if app.engine.hierarchy().object(object_ix).kind != NodeKind::Process {
        return Err("Metrics can be added only to a Process".to_owned());
    }
    let name = required_str(params, "name")?.trim().to_owned();
    if name.is_empty() {
        return Err("Metric name must not be empty".to_owned());
    }
    let direction = match required_str(params, "direction")? {
        "request" => Direction::Request,
        "result" => Direction::Result,
        other => return Err(format!("Unsupported metric direction: {other}")),
    };
    let kind = match optional_str(params, "kind")?.as_deref() {
        None | Some("number") => MetricKind::Number,
        Some("time") => MetricKind::Time,
        Some("date") => MetricKind::Date,
        Some("deadline") => MetricKind::Deadline,
        Some("percentage") => MetricKind::Percentage,
        Some("binary") => MetricKind::Binary,
        Some("duration") => MetricKind::Duration,
        Some("money") => MetricKind::Money,
        Some("text") => MetricKind::Text,
        Some("formula") => MetricKind::Formula,
        Some("timestamp") => MetricKind::Timestamp,
        Some(other) => return Err(format!("Unsupported metric kind: {other}")),
    };
    let entry_id = optional_str(params, "id")?.unwrap_or_else(|| unique_id("entry"));
    if app.engine.find_entry(object_id, &entry_id).is_ok() {
        return Err(format!("Metric entry already exists: {entry_id}"));
    }
    let definition_id = unique_id("metric_def");
    let unit = optional_str(params, "unit")?.unwrap_or_default();
    let commands = vec![
        Command::AddMetricDef {
            id: Some(definition_id.clone()),
            name: name.clone(),
            kind,
            unit: unit.clone(),
            api: None,
        },
        Command::AddMetricEntry {
            object: object_id.to_owned(),
            dir: direction,
            id: Some(entry_id.clone()),
            metric_def: definition_id.clone(),
            name: name.clone(),
            value: MetricValue::Null,
            required: MetricValue::Null,
            max: None,
            fact: MetricValue::Null,
        },
    ];
    let applied = match app.engine.apply_batch(Scope::Root, commands) {
        Ok(applied) => applied,
        Err((index, error)) => {
            app.sync_canvas_from_engine();
            persistence::save_now_result(app)?;
            return Err(format!(
                "Metric command {} failed; earlier commands remain in the journal: {error}",
                index + 1
            ));
        }
    };
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)?;
    Ok(json!({
        "object_id": object_id,
        "entry_id": applied.get(1).and_then(|item| item.created.clone()).unwrap_or(entry_id),
        "metric_def_id": definition_id,
        "name": name,
        "kind": kind,
        "unit": unit,
        "direction": direction,
        "saved": true,
    }))
}

fn connect_metrics(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let from_object = required_str(params, "from_object")?;
    let from_entry = required_str(params, "from_entry")?;
    let to_object = required_str(params, "to_object")?;
    let to_entry = required_str(params, "to_entry")?;
    let (_, from_ix) = app
        .engine
        .find_entry(from_object, from_entry)
        .map_err(|error| error.to_string())?;
    let (_, to_ix) = app
        .engine
        .find_entry(to_object, to_entry)
        .map_err(|error| error.to_string())?;
    if app.engine.hierarchy().object_metric(from_ix).direction != Direction::Result {
        return Err("The source entry must belong to a Result container".to_owned());
    }
    if app.engine.hierarchy().object_metric(to_ix).direction != Direction::Request {
        return Err("The target entry must belong to a Request container".to_owned());
    }
    let throughput = params
        .get("throughput")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_f64()
                .ok_or_else(|| "throughput must be a number".to_owned())
        })
        .transpose()?
        .unwrap_or(100.0);
    if !throughput.is_finite() || throughput <= 0.0 {
        return Err("throughput must be a finite positive percentage".to_owned());
    }
    app.engine
        .apply(
            Scope::Root,
            Command::Connect {
                from_object: from_object.to_owned(),
                from_entry: from_entry.to_owned(),
                to_object: to_object.to_owned(),
                to_entry: to_entry.to_owned(),
                throughput,
            },
        )
        .map_err(|error| error.to_string())?;
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)?;
    Ok(json!({
        "from_object": from_object,
        "from_entry": from_entry,
        "to_object": to_object,
        "to_entry": to_entry,
        "throughput": throughput,
        "saved": true,
    }))
}

fn add_source(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let mut config = SourceConfig::new();
    configure_source(&mut config, params, true)?;
    let source_id = config.id.clone();
    app.sources.registry_mut().add_source(config);
    app.sources.refresh_source(&source_id, true);
    if !app.sources.is_in_flight(&source_id) {
        return Err("Source refresh could not be started".to_owned());
    }
    persistence::save_now_result(app)?;
    Ok(json!({ "source_id": source_id, "started": true }))
}

fn update_source(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let source_id = required_str(params, "source_id")?;
    let mut config = app
        .sources
        .registry()
        .get(source_id)
        .cloned()
        .ok_or_else(|| format!("Source not found: {source_id}"))?;
    if config.deleted || !config.enabled {
        return Err("A deleted or disabled source cannot be updated through this tool".to_owned());
    }
    configure_source(&mut config, params, false)?;
    let refresh = optional_bool(params, "refresh")?.unwrap_or(true);
    app.sources.registry_mut().update_source(config);
    if refresh {
        app.sources.refresh_source(source_id, true);
    }
    persistence::save_now_result(app)?;
    Ok(json!({
        "source_id": source_id,
        "started": refresh && app.sources.is_in_flight(source_id),
    }))
}

fn refresh_source(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let source_id = required_str(params, "source_id")?;
    let source = app
        .sources
        .registry()
        .get(source_id)
        .ok_or_else(|| format!("Source not found: {source_id}"))?;
    if source.deleted || !source.enabled {
        return Err("A deleted or disabled source cannot be refreshed".to_owned());
    }
    let discover = optional_bool(params, "discover")?.unwrap_or(false);
    let already_in_flight = app.sources.is_in_flight(source_id);
    if !already_in_flight {
        app.sources.refresh_source(source_id, discover);
    }
    if !already_in_flight && !app.sources.is_in_flight(source_id) {
        return Err("Source refresh could not be started".to_owned());
    }
    persistence::save_now_result(app)?;
    Ok(json!({
        "source_id": source_id,
        "started": !already_in_flight,
        "already_in_flight": already_in_flight,
    }))
}

fn bind_source_metric(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let source_id = required_str(params, "source_id")?;
    let external_metric_id = required_str(params, "external_metric_id")?;
    let object_id = required_str(params, "object_id")?;
    let entry_id = required_str(params, "entry_id")?;
    let source = app
        .sources
        .registry()
        .get(source_id)
        .ok_or_else(|| format!("Source not found: {source_id}"))?;
    if !source
        .metrics
        .iter()
        .any(|metric| metric.id == external_metric_id)
    {
        return Err(format!("External metric not found: {external_metric_id}"));
    }
    let (_, entry_ix) = app
        .engine
        .find_entry(object_id, entry_id)
        .map_err(|error| error.to_string())?;
    let binding = MetricBinding {
        object: object_id.to_owned(),
        entry: entry_id.to_owned(),
    };
    app.sources
        .add_binding(source_id, external_metric_id, binding.clone());
    app.tick_sources();
    app.sources.refresh_source(source_id, false);
    persistence::save_now_result(app)?;
    Ok(json!({
        "source_id": source_id,
        "external_metric_id": external_metric_id,
        "binding": binding,
        "value": app.engine.values().value[entry_ix.idx()],
        "refresh_started": app.sources.is_in_flight(source_id),
        "saved": true,
    }))
}

fn configure_source(
    config: &mut SourceConfig,
    params: &JsonValue,
    creating: bool,
) -> Result<(), String> {
    if creating || params.get("name").is_some() {
        let name = required_str(params, "name")?.trim();
        if name.is_empty() {
            return Err("Source name must not be empty".to_owned());
        }
        config.name = name.to_owned();
    }
    if creating || params.get("url").is_some() {
        let url = required_str(params, "url")?.trim();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("Source URL must start with http:// or https://".to_owned());
        }
        config.url = url.to_owned();
    }
    if let Some(method) = optional_str(params, "method")? {
        config.method = match method.as_str() {
            "get" => HttpMethod::Get,
            "post" => HttpMethod::Post,
            other => return Err(format!("Unsupported HTTP method: {other}")),
        };
    }
    if let Some(body) = optional_str(params, "body")? {
        if !body.trim().is_empty() {
            serde_json::from_str::<JsonValue>(&body)
                .map_err(|error| format!("Source body must be valid JSON: {error}"))?;
        }
        config.body = body;
    }
    if let Some(mode) = optional_str(params, "auth_mode")? {
        config.auth_mode = match mode.as_str() {
            "none" => AuthMode::None,
            "bearer" => AuthMode::Bearer,
            "header" => AuthMode::Header,
            other => return Err(format!("Unsupported authorization mode: {other}")),
        };
    }
    if let Some(header) = optional_str(params, "auth_header")? {
        config.auth_header = header;
    }
    if let Some(token) = optional_str(params, "auth_token")? {
        config.auth_token = token;
    }
    if config.auth_mode == AuthMode::Header && config.auth_header.trim().is_empty() {
        return Err("auth_header is required for header authorization".to_owned());
    }
    if config.auth_mode != AuthMode::None && config.auth_token.is_empty() {
        return Err("auth_token is required for the selected authorization mode".to_owned());
    }
    if let Some(mode) = optional_str(params, "refresh_mode")? {
        config.refresh_mode = match mode.as_str() {
            "manual" => RefreshMode::Manual,
            "interval" => RefreshMode::Interval,
            other => return Err(format!("Unsupported refresh mode: {other}")),
        };
    }
    if let Some(seconds) = optional_u64(params, "refresh_interval_secs")? {
        if seconds == 0 {
            return Err("refresh_interval_secs must be positive".to_owned());
        }
        config.refresh_interval_secs = seconds;
    }
    if let Some(icon) = optional_str(params, "icon")? {
        config.icon = icon;
    }
    if config.method == HttpMethod::Post && !config.body.trim().is_empty() {
        serde_json::from_str::<JsonValue>(&config.body)
            .map_err(|error| format!("Source body must be valid JSON: {error}"))?;
    }
    Ok(())
}

fn required_str<'a>(params: &'a JsonValue, key: &str) -> Result<&'a str, String> {
    params
        .get(key)
        .and_then(JsonValue::as_str)
        .ok_or_else(|| format!("Missing or invalid string argument: {key}"))
}

fn optional_str(params: &JsonValue, key: &str) -> Result<Option<String>, String> {
    match params.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(value)) => Ok(Some(value.clone())),
        _ => Err(format!("Argument must be a string: {key}")),
    }
}

fn optional_u64(params: &JsonValue, key: &str) -> Result<Option<u64>, String> {
    match params.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("Argument must be a non-negative integer: {key}")),
    }
}

fn optional_bool(params: &JsonValue, key: &str) -> Result<Option<bool>, String> {
    match params.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(value) => value
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("Argument must be boolean: {key}")),
    }
}

//! Маршрутизация MCP-команд и операции над универсальными источниками.

use serde_json::{json, Value as JsonValue};

use super::{descriptions, metrics, objects, state};
use crate::app::sources::model::{AuthMode, HttpMethod, MetricBinding, RefreshMode, SourceConfig};
use crate::app::PolygramApp;
use crate::app::{actions, persistence};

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
        "create_object" => objects::create(app, &params),
        "rename_object" => objects::rename(app, &params),
        "move_object" => objects::move_object(app, &params),
        "set_object_icon" => objects::set_icon(app, &params),
        "set_description" => descriptions::set(app, &params),
        "focus_object" => objects::focus(app, &params),
        "delete_objects" => objects::delete(app, &params),
        "add_metric" => metrics::add(app, &params),
        "update_metric" => metrics::update(app, &params),
        "delete_metric" => metrics::delete(app, &params),
        "connect_metrics" => metrics::connect(app, &params),
        "disconnect_metrics" => metrics::disconnect(app, &params),
        "add_source" => add_source(app, &params),
        "update_source" => update_source(app, &params),
        "refresh_source" => refresh_source(app, &params),
        "bind_source_metric" => bind_source_metric(app, &params),
        "delete_source" => actions::delete_source_request(app, required_str(&params, "source_id")?),
        "get_action_result" => {
            let action_id = required_str(&params, "action_id")?;
            app.actions.result(action_id)
        }
        "save_workspace" => {
            persistence::save_now_result(app)?;
            Ok(json!({ "saved": true }))
        }
        _ => Err(format!("Unknown Polygram command: {method}")),
    }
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

pub(super) fn required_str<'a>(params: &'a JsonValue, key: &str) -> Result<&'a str, String> {
    params
        .get(key)
        .and_then(JsonValue::as_str)
        .ok_or_else(|| format!("Missing or invalid string argument: {key}"))
}

pub(super) fn optional_str(params: &JsonValue, key: &str) -> Result<Option<String>, String> {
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

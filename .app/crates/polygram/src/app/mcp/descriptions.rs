//! Чтение/изменение канонических описаний объектов и записей через MCP.

use polygram_core::{Command, Direction, Scope};
use serde_json::{json, Value as JsonValue};

use crate::app::{persistence, PolygramApp};

pub(super) fn set(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_id = required_str(params, "object_id")?;
    let entry_id = optional_str(params, "entry_id")?;
    let direction = optional_str(params, "direction")?;
    let description = required_str(params, "description")?.trim().to_owned();

    let command = match entry_id {
        Some(entry_id) => {
            let direction = match direction {
                Some("request") => Direction::Request,
                Some("result") => Direction::Result,
                Some(other) => return Err(format!("Unsupported metric direction: {other}")),
                None => return Err("direction is required when entry_id is provided".to_owned()),
            };
            Command::SetEntryDescription {
                object: object_id.to_owned(),
                entry: entry_id.to_owned(),
                direction,
                description: description.clone(),
            }
        }
        None => {
            if direction.is_some() {
                return Err("direction is allowed only together with entry_id".to_owned());
            }
            Command::SetObjectDescription {
                object: object_id.to_owned(),
                description: description.clone(),
            }
        }
    };
    app.engine
        .apply(Scope::Root, command)
        .map_err(|error| error.to_string())?;
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)?;
    Ok(json!({
        "updated": true,
        "saved": true,
        "object_id": object_id,
        "entry_id": entry_id,
        "direction": direction,
        "description": description,
    }))
}

fn required_str<'a>(params: &'a JsonValue, key: &str) -> Result<&'a str, String> {
    params
        .get(key)
        .and_then(JsonValue::as_str)
        .ok_or_else(|| format!("Missing or invalid string parameter: {key}"))
}

fn optional_str<'a>(params: &'a JsonValue, key: &str) -> Result<Option<&'a str>, String> {
    match params.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or_else(|| format!("Invalid string parameter: {key}")),
    }
}

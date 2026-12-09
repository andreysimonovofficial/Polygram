//! Команды агента над объектами: создание, изменение, перемещение и навигация.

use polygram_core::{id_allocator::allocate_id, Command, NodeKind, Scope};
use serde_json::{json, Value as JsonValue};

use super::commands::{optional_str, required_str};
use crate::app::drag::free_cell::find_free_cell_in_dept;
use crate::app::{actions, persistence, PolygramApp};

pub(super) fn create(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let name = required_str(params, "name")?.trim().to_owned();
    if name.is_empty() {
        return Err("Object name must not be empty".to_owned());
    }
    let kind = match required_str(params, "kind")? {
        "department" => NodeKind::Department,
        "process" => NodeKind::Process,
        other => return Err(format!("Unsupported object kind: {other}")),
    };
    // Ручной ID оставлен только для совместимости внешнего MCP. Gemini его не получает.
    let id = optional_str(params, "id")?.unwrap_or_else(|| {
        let existing = app
            .canvas
            .objects
            .iter()
            .map(|object| object.id.clone())
            .collect::<Vec<_>>();
        allocate_id(&existing)
    });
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
            return Err("Only a Department can be a parent".to_owned());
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
    app.camera_navigation.focus_object(created_id.clone());
    Ok(json!({
        "id": created_id,
        "name": name,
        "kind": kind,
        "parent_id": parent,
        "at": applied.at,
        "saved": true,
    }))
}

pub(super) fn rename(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_id = required_str(params, "object_id")?;
    let name = required_str(params, "name")?.trim().to_owned();
    if name.is_empty() {
        return Err("Object name must not be empty".to_owned());
    }
    app.engine
        .apply(
            Scope::Root,
            Command::RenameObject {
                object: object_id.to_owned(),
                name: name.clone(),
            },
        )
        .map_err(|error| error.to_string())?;
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)?;
    Ok(json!({ "updated": true, "object_id": object_id, "name": name, "saved": true }))
}

pub(super) fn set_icon(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_id = required_str(params, "object_id")?;
    let icon = optional_str(params, "icon")?.unwrap_or_default();
    app.engine
        .apply(
            Scope::Root,
            Command::SetObjectIcon {
                object: object_id.to_owned(),
                icon: icon.clone(),
            },
        )
        .map_err(|error| error.to_string())?;
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)?;
    Ok(json!({ "updated": true, "object_id": object_id, "icon": icon, "saved": true }))
}

pub(super) fn move_object(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_id = required_str(params, "object_id")?;
    let parent = optional_str(params, "parent_id")?;
    let current = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == object_id)
        .cloned()
        .ok_or_else(|| format!("Object not found: {object_id}"))?;
    if !matches!(current.kind, NodeKind::Department | NodeKind::Process) {
        return Err("Only Departments and Processes can be moved".to_owned());
    }
    if current.parent == parent && params.get("at").is_none() {
        return Ok(json!({ "updated": false, "object_id": object_id, "parent_id": parent }));
    }
    if let Some(parent_id) = &parent {
        let parent_ix = app
            .engine
            .find_object(parent_id)
            .map_err(|error| error.to_string())?;
        if app.engine.hierarchy().object(parent_ix).kind != NodeKind::Department {
            return Err("Only a Department can be a parent".to_owned());
        }
    }
    let explicit_at = params
        .get("at")
        .filter(|value| !value.is_null())
        .map(|value| serde_json::from_value::<[i32; 2]>(value.clone()))
        .transpose()
        .map_err(|error| format!("Invalid object position: {error}"))?;
    let at = match (explicit_at, parent.as_deref()) {
        (Some(at), _) => at,
        (None, Some(parent_id)) => find_free_cell_in_dept(
            app,
            parent_id,
            current.rect.w,
            current.rect.h,
            object_id,
        )
        .map(|(x, y)| [x, y])
        .unwrap_or([current.rect.x, current.rect.y]),
        (None, None) => [current.rect.x, current.rect.y],
    };
    let mut commands = vec![
        Command::SetObjectParent {
            object: object_id.to_owned(),
            parent: parent.clone(),
        },
        Command::MoveObject {
            object: object_id.to_owned(),
            at,
        },
    ];
    if current.kind == NodeKind::Department {
        let dx = at[0] - current.rect.x;
        let dy = at[1] - current.rect.y;
        for child in descendants(app, object_id) {
            commands.push(Command::MoveObject {
                object: child.id.clone(),
                at: [child.rect.x + dx, child.rect.y + dy],
            });
        }
    }
    app.engine
        .apply_batch(Scope::Root, commands)
        .map_err(|(index, error)| format!("Move command {} failed: {error}", index + 1))?;
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)?;
    app.camera_navigation.focus_object(object_id.to_owned());
    Ok(json!({
        "updated": true,
        "object_id": object_id,
        "parent_id": parent,
        "at": at,
        "saved": true,
    }))
}

pub(super) fn focus(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_id = required_str(params, "object_id")?;
    let object = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == object_id)
        .ok_or_else(|| format!("Object not found: {object_id}"))?;
    app.camera_navigation.focus_object(object.id.clone());
    Ok(json!({
        "focused": true,
        "object_id": object.id,
        "name": object.name,
        "kind": object.kind,
    }))
}

pub(super) fn delete(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_ids = if let Some(values) = params.get("object_ids").and_then(JsonValue::as_array) {
        values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| "object_ids must contain only strings".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        vec![required_str(params, "object_id")?.to_owned()]
    };
    actions::delete_objects_request(app, object_ids)
}

fn descendants(app: &PolygramApp, object_id: &str) -> Vec<polygram_core::ObjectGeom> {
    let mut result = Vec::new();
    let mut parents = vec![object_id.to_owned()];
    while let Some(parent) = parents.pop() {
        for child in app
            .canvas
            .objects
            .iter()
            .filter(|object| object.parent.as_deref() == Some(parent.as_str()))
        {
            parents.push(child.id.clone());
            result.push(child.clone());
        }
    }
    result
}

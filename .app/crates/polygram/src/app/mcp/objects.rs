//! Команды агента над объектами: создание, изменение, перемещение и навигация.

use polygram_core::{id_allocator::allocate_id, Command, Direction, NodeKind, Scope};
use serde_json::{json, Value as JsonValue};

use super::arrange;
use super::commands::{optional_str, required_str};
use crate::app::drag::free_cell::find_free_cell_in_dept;
use crate::app::sidebar::state::{NodeAgentConfig, NodeEntityKind};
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
    let icon = required_str(params, "icon")?.trim().to_owned();
    if icon.is_empty() {
        return Err("Object icon must not be empty".to_owned());
    }
    let description = required_str(params, "description")?.trim().to_owned();
    if description.is_empty() {
        return Err("Object description must not be empty".to_owned());
    }
    let config = match optional_str(params, "entity")?.as_deref() {
        Some("claude") => hired(true),
        Some(entity) => NodeAgentConfig {
            entity: NodeEntityKind::from_code(entity)?,
            ..NodeAgentConfig::default()
        },
        None => usual_executor(app, kind, parent.as_deref()),
    };
    if config.entity == NodeEntityKind::Department
        && (kind != NodeKind::Process || parent.is_none())
    {
        return Err("Отдел может выполнять только процесс, который лежит внутри него.".to_owned());
    }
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
                icon: Some(icon.clone()),
                description: Some(description.clone()),
                direction: None,
            },
        )
        .map_err(|error| error.to_string())?;
    let created_id = applied.created.clone().unwrap_or(id);
    app.sync_canvas_from_engine();
    app.sidebar.set_node_config(&created_id, config);
    persistence::save_now_result(app)?;
    app.focus_object(created_id.clone());
    Ok(json!({
        "id": &created_id,
        "name": name,
        "kind": kind,
        "parent_id": parent,
        "at": applied.at,
        "icon": icon,
        "description": description,
        "entity": app.sidebar.node_config(&created_id).entity,
        "claude": app.sidebar.node_config(&created_id).claude.enabled,
        "saved": true,
    }))
}

/// Новый сотрудник. Claude начинает с «Только читать»: больше прав даёт человек.
fn hired(claude: bool) -> NodeAgentConfig {
    let mut config = NodeAgentConfig {
        entity: NodeEntityKind::Agent,
        ..NodeAgentConfig::default()
    };
    config.claude.enabled = claude;
    config
}

/// Кто работает, если исполнителя не назвали. Карта снимает работу с человека, а не добавляет её:
/// за Отдел отвечает агент, а Процессы внутри выполняет он же.
fn usual_executor(app: &PolygramApp, kind: NodeKind, parent: Option<&str>) -> NodeAgentConfig {
    let led = kind == NodeKind::Process
        && parent.is_some_and(|parent| app.sidebar.node_entity(parent) == NodeEntityKind::Agent);
    if led {
        return NodeAgentConfig {
            entity: NodeEntityKind::Department,
            ..NodeAgentConfig::default()
        };
    }
    hired(app.claude_works())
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
    let named = optional_str(params, "parent_id")?;
    let to_root = params
        .get("to_root")
        .and_then(JsonValue::as_bool)
        .unwrap_or_default();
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
    let placed = params.get("at").is_some_and(|at| !at.is_null());
    // Новое место само по себе не вынимает узел из его Отдела.
    let parent = match (named, to_root) {
        (Some(_), true) => return Err("Укажите что-то одно: parent_id или to_root.".to_owned()),
        (named, true) => named,
        (Some(named), false) => Some(named),
        (None, false) if placed => current.parent.clone(),
        (None, false) => return Err("Укажите, куда перенести: parent_id Отдела, to_root=true для корня карты или место at внутри прежнего Отдела.".to_owned()),
    };
    if current.parent == parent && !placed {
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
        (None, Some(parent_id)) => {
            find_free_cell_in_dept(app, parent_id, current.rect.w, current.rect.h, object_id)
                .map(|(x, y)| [x, y])
                .unwrap_or_else(|| below_children(app, parent_id, object_id))
        }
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
    app.focus_object(object_id.to_owned());
    Ok(json!({
        "updated": true,
        "object_id": object_id,
        "parent_id": parent,
        "at": at,
        "overlaps": arrange::overlaps(app, &[object_id.to_owned()]),
        "saved": true,
    }))
}

/// Место под содержимым Отдела: рамка растёт вниз, а не тянется к прежнему месту узла.
fn below_children(app: &PolygramApp, parent: &str, moved: &str) -> [i32; 2] {
    let children: Vec<_> = app
        .canvas
        .objects
        .iter()
        .filter(|object| object.parent.as_deref() == Some(parent) && object.id != moved)
        .map(|object| object.rect)
        .collect();
    let own = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == parent)
        .map_or((0, 0), |object| {
            (object.rect.x + 1, object.rect.y + arrange::HEADER)
        });
    [
        children.iter().map(|rect| rect.x).min().unwrap_or(own.0),
        children
            .iter()
            .map(|rect| rect.y + rect.h + arrange::GAP)
            .max()
            .unwrap_or(own.1),
    ]
}

pub(super) fn focus(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_id = required_str(params, "object_id")?;
    let object = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == object_id)
        .cloned()
        .ok_or_else(|| format!("Object not found: {object_id}"))?;
    let direction = params
        .get("direction")
        .and_then(JsonValue::as_str)
        .map(|direction| match direction {
            "request" => Ok(Direction::Request),
            "result" => Ok(Direction::Result),
            _ => Err("direction must be request or result".to_owned()),
        })
        .transpose()?;
    let entry_id = params.get("entry_id").and_then(JsonValue::as_str);
    if entry_id.is_some() && direction.is_none() {
        return Err("entry_id requires direction".to_owned());
    }
    if direction.is_some() && object.kind != NodeKind::Process {
        return Err("Container and metric focus require a Process".to_owned());
    }
    if let (Some(direction), Some(entry_id)) = (direction, entry_id) {
        let entries = match direction {
            Direction::Request => &object.requests,
            Direction::Result => &object.results,
        };
        if !entries.iter().any(|entry| entry.name == entry_id) {
            return Err(format!("Metric not found: {entry_id}"));
        }
    }

    match (direction, entry_id) {
        (Some(direction), Some(entry_id)) => {
            app.focus_metric(object.id.clone(), direction, entry_id.to_owned())
        }
        (Some(direction), None) => app.focus_container(object.id.clone(), direction),
        (None, None) => app.focus_object(object.id.clone()),
        (None, Some(_)) => unreachable!("entry direction was validated"),
    }
    Ok(json!({
        "focused": true,
        "object_id": object.id,
        "name": object.name,
        "kind": object.kind,
        "direction": direction,
        "entry_id": entry_id,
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

pub(super) fn descendants(app: &PolygramApp, object_id: &str) -> Vec<polygram_core::ObjectGeom> {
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

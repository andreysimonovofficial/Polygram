//! Команды агента над показателями, их значениями и вычислительными связями.

use chrono::DateTime;
use polygram_core::{types::local_clock, Command, Direction, MetricKind, MetricValue, NodeKind, Repeat, Scope};
use serde_json::{json, Value as JsonValue};

use super::commands::{optional_str, required_str};
use crate::app::{actions, persistence, PolygramApp};

pub(super) fn add(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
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
    let direction = parse_direction(
        optional_str(params, "direction")?
            .as_deref()
            .unwrap_or("result"),
    )?;
    let kind = match optional_str(params, "kind")?.as_deref() {
        // Прежние названия принимаются от агентов со старым описанием инструмента.
        None | Some("number" | "money" | "time" | "formula" | "timestamp") => MetricKind::Number,
        Some("date") => MetricKind::Date,
        Some("deadline") => MetricKind::Deadline,
        Some("repeat") if direction == Direction::Request => MetricKind::Repeat,
        Some("repeat") => return Err("Повтор бывает только в Запросе: по нему Процесс начинает работу сам".to_owned()),
        Some("percentage") => MetricKind::Percentage,
        Some("binary") => MetricKind::Binary,
        Some("duration") => MetricKind::Duration,
        Some("text") => MetricKind::Text,
        Some(other) => return Err(format!("Unsupported metric kind: {other}")),
    };
    // Как и в UI, человекочитаемое имя является ID записи по умолчанию.
    // Gemini не получает аргумент id и не может подставить техническое имя вместо названия.
    let entry_id = optional_str(params, "id")?.unwrap_or_else(|| name.clone());
    if app.engine.find_entry(object_id, &entry_id).is_ok() {
        return Err(format!("Metric entry already exists: {entry_id}"));
    }
    let existing = app
        .published()
        .metric_defs
        .iter()
        .find(|definition| definition.name == name)
        .cloned();
    if let Some(definition) = &existing {
        if definition.kind != kind {
            return Err(format!(
                "Metric definition already exists with another kind: {name}"
            ));
        }
    }
    let definition_id = existing
        .as_ref()
        .map(|definition| definition.id.clone())
        .unwrap_or_else(|| name.clone());
    let unit = optional_str(params, "unit")?.unwrap_or_else(|| {
        existing
            .as_ref()
            .map(|definition| definition.unit.clone())
            .unwrap_or_default()
    });
    let description = required_str(params, "description")?.trim().to_owned();
    if description.is_empty() {
        return Err("Metric description must not be empty".to_owned());
    }
    let mut commands = Vec::new();
    if existing.is_none() {
        commands.push(Command::AddMetricDef {
            id: Some(definition_id.clone()),
            name: name.clone(),
            kind,
            unit: unit.clone(),
            api: None,
        });
    }
    commands.push(Command::AddMetricEntry {
        object: object_id.to_owned(),
        dir: direction,
        id: Some(entry_id.clone()),
        metric_def: definition_id.clone(),
        name: name.clone(),
        value: MetricValue::Null,
        required: MetricValue::Null,
        max: None,
        fact: MetricValue::Null,
    });
    commands.push(Command::SetEntryDescription {
        object: object_id.to_owned(),
        entry: entry_id.clone(),
        direction,
        description: description.clone(),
    });
    let applied = apply_batch(app, commands)?;
    let entry_id = applied
        .last()
        .and_then(|item| item.created.clone())
        .unwrap_or(entry_id);
    app.focus_object(object_id.to_owned());
    Ok(json!({
        "object_id": object_id,
        "entry_id": entry_id,
        "metric_def_id": definition_id,
        "name": name,
        "kind": kind,
        "unit": unit,
        "direction": direction,
        "description": description,
        "saved": true,
    }))
}

/// Меняет только переданные поля. Пустое (`null`) поле значит «не менять»: MCP-клиенты
/// присылают так все незаполненные аргументы. Очистка — только явным списком `clear`.
pub(super) fn update(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_id = required_str(params, "object_id")?;
    let entry_id = required_str(params, "entry_id")?;
    let (_, entry_ix) = app
        .engine
        .find_entry(object_id, entry_id)
        .map_err(|error| error.to_string())?;
    let metadata = app.engine.hierarchy().object_metric(entry_ix);
    let definition = app
        .engine
        .hierarchy()
        .metric_def(metadata.metric_def)
        .clone();
    if metadata.direction == Direction::Request && ["value", "fact"].iter().any(|key| params.get(*key).is_some_and(|value| !value.is_null())) {
        return Err("Значение Запроса приходит по связи из Результата другого Процесса. Здесь задаётся только нужное: required".to_owned());
    }
    let mut commands = Vec::new();
    if let Some(name) = optional_str(params, "name")? {
        if name.trim().is_empty() {
            return Err("Metric name must not be empty".to_owned());
        }
        commands.push(Command::RenameMetricEntry {
            object: object_id.to_owned(),
            entry: entry_id.to_owned(),
            name,
        });
    }
    if let Some(unit) = optional_str(params, "unit")? {
        commands.push(Command::SetMetricDefUnit {
            metric_def: definition.ext_id,
            unit,
        });
    }
    let cleared = cleared_fields(params)?;
    let field = |key: &str| -> Result<Option<MetricValue>, String> {
        let given = params.get(key).is_some_and(|value| !value.is_null());
        match (given, cleared.contains(&key)) {
            (true, true) => Err(format!("Field is both set and cleared: {key}")),
            (true, false) => parse_metric_value(params, key, definition.kind).map(Some),
            (false, true) => Ok(Some(MetricValue::Null)),
            (false, false) => Ok(None),
        }
    };
    let formula = optional_str(params, "formula")?;
    if let Some(text) = &formula {
        let formula = match text.trim() {
            "" => String::new(),
            text => app.engine.read_formula(object_id, text)?,
        };
        commands.push(Command::SetFormula { object: object_id.to_owned(), entry: entry_id.to_owned(), formula });
    } else if !metadata.formula.is_empty() && ["value", "fact"].iter().any(|key| params.get(*key).is_some_and(|value| !value.is_null())) {
        return Err("Это значение считает формула. Чтобы записать своё, сначала убери её: formula=\"\"".to_owned());
    }
    for (key, required) in [("value", false), ("required", true)] {
        if let Some(value) = field(key)? {
            commands.push(if required {
                Command::SetRequired {
                    object: object_id.to_owned(),
                    entry: entry_id.to_owned(),
                    required: value,
                }
            } else {
                Command::SetValue {
                    object: object_id.to_owned(),
                    entry: entry_id.to_owned(),
                    value,
                }
            });
        }
    }
    if let Some(fact) = field("fact")? {
        commands.push(Command::SetFact {
            object: object_id.to_owned(),
            entry: entry_id.to_owned(),
            fact,
        });
    }
    if let Some(max) = field("max")? {
        let max = (max != MetricValue::Null).then_some(max);
        commands.push(Command::SetMax {
            object: object_id.to_owned(),
            entry: entry_id.to_owned(),
            max,
        });
    }
    if commands.is_empty() {
        return Err("No metric fields to update".to_owned());
    }
    apply_batch(app, commands)?;
    Ok(json!({
        "updated": true,
        "object_id": object_id,
        "entry_id": entry_id,
        "saved": true,
    }))
}

pub(super) fn connect(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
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
    app.engine
        .apply(
            Scope::Root,
            Command::Connect {
                from_object: from_object.to_owned(),
                from_entry: from_entry.to_owned(),
                to_object: to_object.to_owned(),
                to_entry: to_entry.to_owned(),
                // Поле нужно только для чтения старых журналов; передача полная.
                throughput: 100.0,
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
        "saved": true,
    }))
}

pub(super) fn disconnect(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let from_object = required_str(params, "from_object")?;
    let from_entry = required_str(params, "from_entry")?;
    let to_object = required_str(params, "to_object")?;
    let to_entry = required_str(params, "to_entry")?;
    app.engine
        .apply(
            Scope::Root,
            Command::Disconnect {
                from_object: from_object.to_owned(),
                from_entry: from_entry.to_owned(),
                to_object: to_object.to_owned(),
                to_entry: to_entry.to_owned(),
            },
        )
        .map_err(|error| error.to_string())?;
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)?;
    Ok(json!({ "disconnected": true, "saved": true }))
}

pub(super) fn delete(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    actions::delete_metric_request(
        app,
        required_str(params, "object_id")?,
        required_str(params, "entry_id")?,
    )
}

fn apply_batch(
    app: &mut PolygramApp,
    commands: Vec<Command>,
) -> Result<Vec<polygram_core::Applied>, String> {
    match app.engine.apply_batch(Scope::Root, commands) {
        Ok(applied) => {
            app.sync_canvas_from_engine();
            persistence::save_now_result(app)?;
            Ok(applied)
        }
        Err((index, error)) => {
            app.sync_canvas_from_engine();
            persistence::save_now_result(app)?;
            Err(format!(
                "Metric command {} failed; earlier commands remain saved: {error}",
                index + 1
            ))
        }
    }
}

fn cleared_fields(params: &JsonValue) -> Result<Vec<&str>, String> {
    let Some(list) = params.get("clear").filter(|list| !list.is_null()) else {
        return Ok(Vec::new());
    };
    let error = || "clear must list only value, required, fact or max".to_owned();
    list.as_array()
        .ok_or_else(error)?
        .iter()
        .map(|name| {
            name.as_str()
                .filter(|name| ["value", "required", "fact", "max"].contains(name))
                .ok_or_else(error)
        })
        .collect()
}

fn parse_direction(value: &str) -> Result<Direction, String> {
    match value {
        "request" => Ok(Direction::Request),
        "result" => Ok(Direction::Result),
        other => Err(format!("Unsupported metric direction: {other}")),
    }
}

fn parse_metric_value(
    params: &JsonValue,
    key: &str,
    kind: MetricKind,
) -> Result<MetricValue, String> {
    let value = params
        .get(key)
        .ok_or_else(|| format!("Missing metric value: {key}"))?;
    if value.is_null() {
        return Ok(MetricValue::Null);
    }
    let number = || {
        value
            .as_f64()
            .or_else(|| {
                value
                    .as_str()
                    .and_then(|text| text.trim().replace(',', ".").parse().ok())
            })
            .filter(|number: &f64| number.is_finite())
            .ok_or_else(|| format!("{key} must be a finite number"))
    };
    match kind {
        MetricKind::Number => Ok(MetricValue::Number(number()?)),
        MetricKind::Percentage => Ok(MetricValue::Percentage(number()?)),
        MetricKind::Duration => Ok(MetricValue::Duration(number()?.round() as i64)),
        MetricKind::Repeat => value
            .as_str()
            .and_then(|text| Repeat::parse(text, local_clock(chrono::Utc::now())))
            .map(MetricValue::Repeat)
            .ok_or_else(|| {
                format!("{key}: напишите повтор словами, например «каждый день в 09:00», «пн, ср в 10:30», «15-го числа в 12:00» или «каждые 3 ч»")
            }),
        MetricKind::Binary => value
            .as_bool()
            .map(MetricValue::Binary)
            .ok_or_else(|| format!("{key} must be boolean")),
        MetricKind::Date | MetricKind::Deadline => {
            let text = value
                .as_str()
                .ok_or_else(|| format!("{key} must be an RFC3339 date string"))?;
            let parsed = DateTime::parse_from_rfc3339(text)
                .map(local_clock)
                .map_err(|error| format!("Invalid date in {key}: {error}"))?;
            if kind == MetricKind::Date {
                Ok(MetricValue::Date(parsed))
            } else {
                Ok(MetricValue::Deadline(parsed))
            }
        }
        _ => value
            .as_str()
            .map(|text| MetricValue::Text(text.to_owned()))
            .ok_or_else(|| format!("{key} must be a string")),
    }
}

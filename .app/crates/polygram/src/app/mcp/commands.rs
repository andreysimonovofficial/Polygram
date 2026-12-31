//! Маршрутизация MCP-команд и операции над универсальными источниками.

use serde_json::{json, Value as JsonValue};

use super::{arrange, brief::Brief, descriptions, metrics, notes, objects, room::Room, state};
use crate::app::runs::RunControl;
use crate::app::sidebar::state::ChatWidget;
use crate::app::sources::catalog::Service;
use crate::app::sources::model::{AuthMode, HttpMethod, MetricBinding, RefreshMode, SourceConfig};
use crate::app::PolygramApp;
use crate::app::{actions, persistence};

pub(super) mod nodes;
use nodes::*;
mod services;
use services::*;

/// Исполняет один запрос в UI-потоке и не раскрывает секреты в ответах.
/// Агент Отдела или Процесса остаётся в своей комнате.
pub fn execute(
    app: &mut PolygramApp,
    method: &str,
    mut params: JsonValue,
) -> Result<JsonValue, String> {
    let who = author(app, &params);
    if let Some(fields) = params.as_object_mut() {
        fields.remove(GIVER);
    }
    let poly = params["agent_node"] == crate::app::sidebar::model::AGENT_ROOT_ID;
    if method == "mark_result" {
        // Внешний помощник не человек: доказательство нужно и ему.
        params["source_id"] = json!(if poly {
            crate::app::sidebar::model::AGENT_ROOT_ID
        } else {
            OUTSIDE
        });
    }
    let room = Room::of(app, &mut params)?;
    if poly && method == "save_skill" {
        params["object_id"] = json!(crate::app::sidebar::model::AGENT_ROOT_ID);
    }
    if poly
        && method == "write_note"
        && params
            .get("object_id")
            .and_then(JsonValue::as_str)
            .is_none_or(|id| id.trim().is_empty())
    {
        params["object_id"] = json!(crate::app::sidebar::model::AGENT_ROOT_ID);
    }
    if poly && method == "send_message" {
        // Ответ вернётся в этот же разговор.
        params["source_session"] = json!(app.poly_session());
    }
    if let Some(room) = &room {
        room.check(app, method, &mut params)?;
    }
    let brief = Brief::take(method, &params);
    app.record_user();
    let result = match poly.then(|| by_poly(app, method, &params)).flatten() {
        Some(result) => result,
        None => run(app, method, params),
    };
    // Команда могла изменить карту и до своей ошибки.
    app.record(&who, "");
    let mut result = result?;
    if let Some(room) = room {
        room.trim(app, method, &mut result);
    }
    match brief {
        Some(brief) => brief.answer(result),
        None => Ok(result),
    }
}

/// Настройки Поли меняет карточкой в чате: важное ждёт «Да» человека.
fn by_poly(
    app: &mut PolygramApp,
    method: &str,
    params: &JsonValue,
) -> Option<Result<JsonValue, String>> {
    let text = |name: &str| params.get(name).and_then(JsonValue::as_str);
    let node = text("object_id").unwrap_or_default();
    let mut changes: Vec<(&str, &str, String)> = Vec::new();
    match method {
        "ask_agent" => {
            return Some(required_str(params, "task").and_then(|task| app.ask_helper(task)))
        }
        "call_node" => return Some(app.call_by_poly(node, text("question").unwrap_or_default())),
        "connect_service" => return Some(app.connect_service(params)),
        "list_tools" => return Some(app.tools_for_poly(node)),
        "offer_tools" => return Some(app.offer_tools(node, params)),
        "show_place" => {
            return Some(
                required_str(params, "place").and_then(|place| app.show_by_poly(place, node)),
            )
        }
        "change_setting" => match required_str(params, "setting") {
            Ok(setting) => {
                changes.push((setting, node, text("value").unwrap_or_default().to_owned()))
            }
            Err(error) => return Some(Err(error)),
        },
        "configure_model" => {
            if text("base_url").is_some_and(|url| !url.trim().is_empty()) {
                return Some(Err(
                    "Адрес LiteLLM вписывает человек: настройки, «Аккаунты».".to_owned(),
                ));
            }
            let named = |name| text(name).unwrap_or_default();
            changes.push((
                "model",
                text("capability").unwrap_or("text"),
                format!("{}:{}", named("provider"), named("model")),
            ));
        }
        "configure_node" => {
            changes.extend(text("entity").map(|entity| ("executor", node, entity.to_owned())));
            changes.extend(text("model").map(|model| ("model", node, model.trim().to_owned())));
            let calls = params.get("accepts_calls").and_then(JsonValue::as_bool);
            changes.extend(calls.map(|on| {
                (
                    "accepts_calls",
                    node,
                    if on { "on" } else { "off" }.to_owned(),
                )
            }));
        }
        "configure_node_models" => {
            for (name, kind) in [
                ("department_model", "departments"),
                ("process_model", "processes"),
            ] {
                changes.extend(text(name).map(|model| ("model", kind, model.trim().to_owned())));
            }
        }
        _ => return None,
    }
    if changes.is_empty() {
        return Some(Err("Не указано, что поменять.".to_owned()));
    }
    // Одна неудача не прячет от Поли то, что уже сделано.
    let mut results: Vec<JsonValue> = changes
        .into_iter()
        .map(|(setting, node, value)| {
            app.change_by_poly(setting, node, &value).unwrap_or_else(
                |error| json!({ "setting": setting, "changed": false, "error": error }),
            )
        })
        .collect();
    Some(
        match (
            results.len(),
            results[0].get("error").and_then(JsonValue::as_str),
        ) {
            (1, Some(error)) => Err(error.to_owned()),
            (1, None) => Ok(results.remove(0)),
            _ => Ok(json!({ "changes": results })),
        },
    )
}

/// Помощник человека вне Polygram.
pub(crate) const OUTSIDE: &str = "outside";

/// Кто дал команду. Подпись агента ставит приложение, модель её не меняет.
fn author(app: &PolygramApp, params: &JsonValue) -> String {
    let node = params.get("agent_node").and_then(JsonValue::as_str);
    node.map_or_else(|| "Внешний помощник".to_owned(), |id| app.author(id))
}

fn run(app: &mut PolygramApp, method: &str, params: JsonValue) -> Result<JsonValue, String> {
    match method {
        "get_workspace" => Ok(state::workspace(app)),
        // Сообщение от ноутбука пользователя: что в нём, знают только он и этот сервер.
        "account_message" => Ok(app.account_message(&params)),
        "list_devices" => app.list_devices(),
        "find_notes" => notes::find(app, &params),
        "read_note" => notes::read(app, &params),
        "write_note" => notes::write(app, &params),
        "delete_note" => notes::delete(app, &params),
        "remember" | "save_skill" => {
            let node = required_str(&params, "object_id")?;
            match method {
                "remember" if crate::app::sidebar::model::is_root_id(&node) => {
                    Err("Память есть у Отделов и Процессов.".to_owned())
                }
                "remember" => app.remember_for_node(&node, &params),
                _ => app.save_skill(&node, &params),
            }
        }
        "mark_result" => app.mark_result(&params),
        "get_execution_status" => {
            let object_id = params.get("object_id").and_then(JsonValue::as_str);
            Ok(app.execution_status(object_id))
        }
        "send_message" => {
            let target_id = params
                .get("target_id")
                .and_then(JsonValue::as_str)
                .unwrap_or("agent-poly");
            let text = required_str(&params, "text")?.to_owned();
            let event_id = params
                .get("event_id")
                .and_then(JsonValue::as_str)
                .map(str::to_owned);
            if let Some(source_id) = params.get("source_id").and_then(JsonValue::as_str) {
                let mut widgets: Vec<ChatWidget> = match params.get("widgets") {
                    None | Some(JsonValue::Null) => Vec::new(),
                    Some(value) => serde_json::from_value(value.clone())
                        .map_err(|error| format!("Invalid widgets: {error}"))?,
                };
                // Заметку прикладывает только человек: вложение открывает её получателю.
                widgets.retain(|widget| !matches!(widget, ChatWidget::Note { .. }));
                let hop = params.get("hop").and_then(JsonValue::as_u64).unwrap_or(0);
                let hop = u8::try_from(hop).map_err(|_| "hop is too large".to_owned())?;
                let session = params
                    .get("source_session")
                    .and_then(JsonValue::as_str)
                    .filter(|id| !id.is_empty());
                // Агенты Polygram подписаны своей сессией, внешний помощник — нет.
                app.outside_message = match params.get("source_session").and_then(JsonValue::as_str)
                {
                    Some(session)
                        if params["agent_node"] == crate::app::sidebar::model::AGENT_ROOT_ID =>
                    {
                        !app.poly_speaks_for_person(session)
                    }
                    session => session.is_none(),
                };
                let routed = app.route_node_message(
                    source_id, session, target_id, text, widgets, hop, event_id,
                )?;
                return Ok(json!({
                    "source_id": source_id,
                    "target_id": routed.target_id,
                    "event_id": routed.event_id,
                    "reply_queued": routed.reply_queued,
                    "reply_error": routed.reply_error,
                    "saved": true,
                }));
            }
            // Совместимость прежнего RPC: системное сообщение в чат Поли без маршрута.
            if target_id != "agent-poly"
                && !app
                    .canvas
                    .objects
                    .iter()
                    .any(|object| object.id == target_id)
            {
                return Err(format!("Чат объекта не найден: {target_id}"));
            }
            let event_id = event_id
                .unwrap_or_else(|| crate::app::id::unique_id(&format!("mcp-message-{target_id}")));
            let inserted = app.sidebar.append_message_once(
                target_id,
                crate::app::sidebar::state::MessageRole::Agent,
                text,
                event_id.clone(),
            );
            if !inserted {
                return Err("Сообщение с таким event_id уже существует или пусто.".to_owned());
            }
            persistence::save_now_result(app)?;
            Ok(json!({ "target_id": target_id, "event_id": event_id, "saved": true }))
        }
        "create_image" => app.create_image(&params),
        "control_execution" => control_execution(app, &params),
        "configure_model" => configure_model(app, &params),
        "configure_node" => configure_node(app, &params),
        "configure_node_models" => configure_node_models(app, &params),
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
        "authorize_source" => authorize_source(app, &params),
        "get_google_oauth_status" => get_google_oauth_status(app, &params),
        "request_secret" => request_secret(app, &params),
        "create_object" => objects::create(app, &params),
        "rename_object" => objects::rename(app, &params),
        "move_object" => objects::move_object(app, &params),
        "arrange_objects" => arrange::arrange(app, &params),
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

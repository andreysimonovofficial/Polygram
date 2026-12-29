//! Маршрутизация MCP-команд и операции над универсальными источниками.

use serde_json::{Value as JsonValue, json};

use super::{brief::Brief, descriptions, metrics, notes, objects, room::Room, state};
use crate::app::PolygramApp;
use crate::app::runs::RunControl;
use crate::app::sidebar::model::{USER_ROOT_ID, is_root_id};
use crate::app::sidebar::state::ChatWidget;
use crate::app::sidebar::todo::TodoState;
use crate::app::sources::catalog::Service;
use crate::app::sources::model::{AuthMode, HttpMethod, MetricBinding, RefreshMode, SourceConfig};
use crate::app::{actions, persistence};

/// Исполняет один запрос в UI-потоке и не раскрывает секреты в ответах.
/// Агент Отдела или Процесса остаётся в своей комнате.
pub fn execute(
    app: &mut PolygramApp,
    method: &str,
    mut params: JsonValue,
) -> Result<JsonValue, String> {
    let who = author(app, &params);
    let poly = params["agent_node"] == crate::app::sidebar::model::AGENT_ROOT_ID;
    if method == "mark_result" {
        // Внешний помощник не человек: доказательство нужно и ему.
        params["source_id"] = json!(if poly { crate::app::sidebar::model::AGENT_ROOT_ID } else { OUTSIDE });
    }
    let room = Room::of(app, &mut params)?;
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
fn by_poly(app: &mut PolygramApp, method: &str, params: &JsonValue) -> Option<Result<JsonValue, String>> {
    let text = |name: &str| params.get(name).and_then(JsonValue::as_str);
    let node = text("object_id").unwrap_or_default();
    let mut changes: Vec<(&str, &str, String)> = Vec::new();
    match method {
        "show_place" => return Some(required_str(params, "place").and_then(|place| app.show_by_poly(place, node))),
        "change_setting" => match required_str(params, "setting") {
            Ok(setting) => changes.push((setting, node, text("value").unwrap_or_default().to_owned())),
            Err(error) => return Some(Err(error)),
        },
        "configure_model" => {
            if text("base_url").is_some_and(|url| !url.trim().is_empty()) {
                return Some(Err("Адрес LiteLLM вписывает человек: настройки, «Аккаунты».".to_owned()));
            }
            let named = |name| text(name).unwrap_or_default();
            changes.push(("model", text("capability").unwrap_or("text"), format!("{}:{}", named("provider"), named("model"))));
        }
        "configure_node" => {
            changes.extend(text("entity").map(|entity| ("executor", node, entity.to_owned())));
            changes.extend(text("model").map(|model| ("model", node, model.trim().to_owned())));
            let calls = params.get("accepts_calls").and_then(JsonValue::as_bool);
            changes.extend(calls.map(|on| ("accepts_calls", node, if on { "on" } else { "off" }.to_owned())));
        }
        "configure_node_models" => {
            for (name, kind) in [("department_model", "departments"), ("process_model", "processes")] {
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
        .map(|(setting, node, value)| app.change_by_poly(setting, node, &value).unwrap_or_else(|error| json!({ "setting": setting, "changed": false, "error": error })))
        .collect();
    Some(match (results.len(), results[0].get("error").and_then(JsonValue::as_str)) {
        (1, Some(error)) => Err(error.to_owned()),
        (1, None) => Ok(results.remove(0)),
        _ => Ok(json!({ "changes": results })),
    })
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
        "fix_task" => fix_task(app, &params),
        "find_notes" => notes::find(app, &params),
        "read_note" => notes::read(app, &params),
        "write_note" => notes::write(app, &params),
        "delete_note" => notes::delete(app, &params),
        "delete_task" => delete_task(app, &params),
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
                let session = params.get("source_session").and_then(JsonValue::as_str).filter(|id| !id.is_empty());
                // Агенты Polygram подписаны своей сессией, внешний помощник — нет.
                app.outside_message = params.get("source_session").is_none();
                let routed =
                    app.route_node_message(source_id, session, target_id, text, widgets, hop, event_id)?;
                if let Some(todo) = optional_str(&params, "todo_id")? {
                    app.hand_todo(&todo, &routed.target_id, &routed.event_id);
                }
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

/// Срок от агента: дата, время по RFC3339 или слова «завтра в 9». Пустая строка убирает срок.
fn read_due(text: &str) -> Result<Option<chrono::NaiveDateTime>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if let Ok(moment) = chrono::DateTime::parse_from_rfc3339(text) {
        return Ok(Some(moment.with_timezone(&chrono::Local).naive_local()));
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Ok(Some(date.and_time(chrono::NaiveTime::MIN)));
    }
    for format in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"] {
        if let Ok(moment) = chrono::NaiveDateTime::parse_from_str(text, format) {
            return Ok(Some(moment));
        }
    }
    let (date, time) = crate::app::interaction::metric::moment::read_words(text, chrono::Local::now().naive_local())
        .ok_or_else(|| format!("Непонятный срок «{text}». Например: 2026-12-28, завтра в 9, в пятницу"))?;
    Ok(Some(date.and_time(time.unwrap_or_default())))
}

/// Записывает задачу в To-Do: пользователя «Я» либо указанного Отдела, Процесса или Поли.
pub(crate) fn fix_task(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let title = required_str(params, "title")?.trim().to_owned();
    if title.is_empty() {
        return Err("Название задачи не должно быть пустым.".to_owned());
    }
    let owner = optional_str(params, "object_id")?
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| USER_ROOT_ID.to_owned());
    if !is_root_id(&owner) && !app.canvas.objects.iter().any(|object| object.id == owner) {
        return Err(format!("Отдел или Процесс не найден: {owner}"));
    }
    let mut details = Vec::new();
    for (key, label) in [
        ("text", ""),
        ("goal", "Цель: "),
        ("result", "Требуемый результат: "),
        ("constraints", "Ограничения: "),
    ] {
        let value = optional_str(params, key)?.unwrap_or_default();
        let value = value.trim();
        if !value.is_empty() && value != title {
            details.push(format!("{label}{value}"));
        }
    }
    let append = optional_bool(params, "append")?.unwrap_or(false);
    let done = optional_bool(params, "done")?;
    let due = optional_str(params, "due")?.map(|text| read_due(&text)).transpose()?;
    let state = optional_str(params, "state")?.map(|code| TodoState::from_code(&code)).transpose()?;
    let item = app.sidebar.record_todo(&owner, &title, &details.join("\n"), append, done);
    if let Some(due) = due {
        item.set_due(due, chrono::Local::now().naive_local());
    }
    if let Some(state) = state {
        item.state = state;
    }
    app.voice.mark_notes_changed();
    persistence::save_now_result(app)?;
    Ok(json!({
        "saved": true,
        "object_id": owner,
        "title": title,
        "done": done.unwrap_or(false),
    }))
}

/// Удалённую задачу не возвращает ничего, поэтому агент получает её целиком и может записать снова.
fn delete_task(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let item = app.sidebar.remove_todo(&required_str(params, "todo_id")?).ok_or("Такой задачи нет. ID задач есть в get_workspace.")?;
    app.voice.mark_notes_changed();
    persistence::save_now_result(app)?;
    Ok(json!({ "deleted": true, "task": item }))
}

fn configure_model(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    use crate::app::voice::{ModelCapability, ModelProvider};

    let capability = match required_str(params, "capability")? {
        "text" => ModelCapability::Text,
        "image" => ModelCapability::Image,
        "video" => ModelCapability::Video,
        "voice" => ModelCapability::Voice,
        other => return Err(format!("Неизвестная способность модели: {other}")),
    };
    let provider = match required_str(params, "provider")? {
        "gemini" => ModelProvider::Gemini,
        "litellm" => ModelProvider::LiteLlm,
        other => return Err(format!("Неизвестный провайдер: {other}")),
    };
    let model = required_str(params, "model")?.to_owned();
    app.voice.set_provider(capability, provider);
    app.voice.select_model(capability, model.clone());
    if let Some(base_url) = params.get("base_url").and_then(JsonValue::as_str) {
        app.voice.set_litellm_base_url(base_url.to_owned());
    }
    persistence::save_now_result(app)?;
    Ok(json!({
        "capability": required_str(params, "capability")?,
        "provider": required_str(params, "provider")?,
        "model": model,
        "saved": true,
    }))
}

fn configure_node(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    use crate::app::sidebar::model::SidebarTargetKind;
    use crate::app::sidebar::state::NodeEntityKind;
    use crate::app::voice::NodeModelSource;

    let object_id = required_str(params, "object_id")?;
    let target_kind = match app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == object_id)
        .map(|object| object.kind)
    {
        Some(polygram_core::NodeKind::Department) => SidebarTargetKind::Department,
        Some(polygram_core::NodeKind::Process) => SidebarTargetKind::Process,
        _ => return Err(format!("Отдел или Процесс не найден: {object_id}")),
    };
    let mut config = app.sidebar.node_config(object_id);
    if let Some(entity) = optional_str(params, "entity")? {
        config.entity = NodeEntityKind::from_code(&entity)?;
        app.check_executor(object_id, config.entity)?;
    }
    if let Some(model) = optional_str(params, "model")? {
        config.model = model.trim().to_owned();
    }
    if let Some(accepts_calls) = optional_bool(params, "accepts_calls")? {
        config.calls_off = !accepts_calls;
    }
    app.sidebar.set_node_config(object_id, config.clone());
    let resolved = app.voice.node_text_config(target_kind, &config.model);
    persistence::save_now_result(app)?;
    Ok(json!({
        "object_id": object_id,
        "entity": config.entity,
        "accepts_calls": !config.calls_off,
        "model_override": config.model,
        "effective_model": resolved.config.model,
        "provider": resolved.config.provider,
        "source": match resolved.source {
            NodeModelSource::Node => "node",
            NodeModelSource::NodeType => "node_type",
            NodeModelSource::Application => "application",
        },
        "saved": true,
    }))
}

fn configure_node_models(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    use crate::app::sidebar::model::SidebarTargetKind;

    if let Some(model) = optional_str(params, "department_model")? {
        app.voice
            .set_node_type_model(SidebarTargetKind::Department, model);
    }
    if let Some(model) = optional_str(params, "process_model")? {
        app.voice
            .set_node_type_model(SidebarTargetKind::Process, model);
    }
    persistence::save_now_result(app)?;
    Ok(json!({
        "department_model": app.voice.node_type_model(SidebarTargetKind::Department),
        "process_model": app.voice.node_type_model(SidebarTargetKind::Process),
        "saved": true,
    }))
}

fn control_execution(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let object_id = required_str(params, "object_id")?;
    let action = required_str(params, "action")?;
    let control = match action {
        "start" | "retry" | "single_cycle" => RunControl::Start,
        "pause" => RunControl::Pause,
        "resume" => RunControl::Resume,
        "pause_toggle" => RunControl::PauseToggle,
        _ => return Err(format!("Неизвестное действие выполнения: {action}")),
    };
    let message = app.control_run(object_id, control)?;
    Ok(json!({
        "object_id": object_id,
        "action": action,
        "message": message,
        "status": app.execution_status(Some(object_id)),
    }))
}

fn add_source(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let mut config = SourceConfig::new();
    configure_source(&mut config, params, true)?;
    let source_id = config.id.clone();
    let needs_google_authorization = config.auth_mode == AuthMode::OAuth2Refresh
        && config.auth_secret_ref.is_empty()
        && config.auth_token.is_empty();
    app.sources.registry_mut().add_source(config);
    if !needs_google_authorization {
        app.sources.refresh_source(&source_id, true);
        if !app.sources.is_in_flight(&source_id) {
            return Err("Source refresh could not be started".to_owned());
        }
    }
    persistence::save_now_result(app)?;
    Ok(json!({
        "source_id": source_id,
        "started": !needs_google_authorization,
        "authorization_required": needs_google_authorization
    }))
}

fn authorize_source(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let source_id = required_str(params, "source_id")?;
    app.sources.start_google_authorization(source_id)?;
    Ok(json!({
        "source_id": source_id,
        "authorization_started": true,
        "status": "pending"
    }))
}

fn get_google_oauth_status(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let source_id = required_str(params, "source_id")?;
    let Some(status) = app.sources.oauth_authorization_status(source_id) else {
        return Ok(json!({
            "source_id": source_id,
            "status": "not_started"
        }));
    };
    Ok(json!({
        "source_id": source_id,
        "status": if status.pending {
            "pending"
        } else if status.error.is_some() {
            "failed"
        } else if status.properties_pending {
            "properties_pending"
        } else {
            "authorized"
        },
        "authorized": status.authorized,
        "properties_pending": status.properties_pending,
        "error": status.error,
        "properties_error": status.property_error,
        "properties": status.properties
    }))
}

fn request_secret(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let target_id = params
        .get("target_id")
        .and_then(JsonValue::as_str)
        .unwrap_or(crate::app::sidebar::model::AGENT_ROOT_ID);
    if target_id != crate::app::sidebar::model::AGENT_ROOT_ID
        && !app
            .canvas
            .objects
            .iter()
            .any(|object| object.id == target_id)
    {
        return Err(format!("Chat target not found: {target_id}"));
    }
    let title = required_str(params, "title")?.trim();
    if title.is_empty() {
        return Err("Secret prompt title must not be empty".to_owned());
    }
    let secret_ref = crate::app::id::unique_id("source_secret");
    let provider = format!("source:{secret_ref}");
    let mut result = app.actions.request_secret(target_id, &secret_ref)?;
    let action_id = result["action_id"]
        .as_str()
        .ok_or_else(|| "Secret request did not return an action ID".to_owned())?
        .to_owned();
    let event_id = format!("{action_id}:prompt");
    let inserted = app.sidebar.append_widget_message_once(
        target_id,
        crate::app::sidebar::state::MessageRole::Agent,
        format!(
            "{title}\nВведите значение в защищённом поле ниже — не отправляйте его сообщением."
        ),
        event_id.clone(),
        vec![crate::app::sidebar::state::ChatWidget::Secret {
            title: title.to_owned(),
            provider,
            configured: false,
        }],
    );
    if !inserted {
        app.actions.cancel_secret_request(&action_id);
        return Err("Could not display the secure secret-entry form".to_owned());
    }
    if let Err(error) = persistence::save_now_result(app) {
        app.actions.cancel_secret_request(&action_id);
        app.sidebar.remove_message(target_id, &event_id);
        return Err(error);
    }
    if let Some(object) = result.as_object_mut() {
        object.insert("secret_ref".to_owned(), json!(secret_ref));
    }
    Ok(result)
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
    // Мост передаёт незаполненные поля как null: это «не менять», а не пустое значение.
    let mut params = params.clone();
    if let Some(fields) = params.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
    let params = &params;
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
        if crate::app::sources::model::url_contains_secret_query(url) {
            return Err(
                "Do not put credentials in the URL. Call request_secret and use auth_mode=query with auth_secret_ref."
                    .to_owned(),
            );
        }
        config.url = url.to_owned();
        if creating {
            config.icon = Service::by_url(url).code().to_owned();
        }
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
            "query" => AuthMode::Query,
            "oauth2_refresh" => AuthMode::OAuth2Refresh,
            other => return Err(format!("Unsupported authorization mode: {other}")),
        };
    }
    if let Some(header) = optional_str(params, "auth_header")? {
        config.auth_header = header;
    }
    if params.get("auth_token").is_some() {
        return Err(
            "Do not send secrets to this tool; call request_secret and pass auth_secret_ref."
                .to_owned(),
        );
    }
    if let Some(query) = optional_str(params, "auth_query")? {
        config.auth_query = query;
    }
    if let Some(client_id) = optional_str(params, "oauth_client_id")? {
        config.oauth_client_id = client_id.trim().to_owned();
    }
    if let Some(scope) = optional_str(params, "oauth_scope")? {
        config.oauth_scope = scope.trim().to_owned();
    }
    if let Some(secret_ref) = optional_str(params, "auth_secret_ref")? {
        config.auth_secret_ref = secret_ref;
    }
    if config.auth_mode == AuthMode::Header && config.auth_header.trim().is_empty() {
        return Err("auth_header is required for header authorization".to_owned());
    }
    if config.auth_mode == AuthMode::Query && config.auth_query.trim().is_empty() {
        return Err("auth_query is required for query authorization".to_owned());
    }
    if config.auth_mode == AuthMode::OAuth2Refresh {
        if config.oauth_client_id.trim().is_empty() {
            return Err(
                "oauth_client_id is required for OAuth 2.0 refresh authorization".to_owned(),
            );
        }
    }
    if config.auth_mode != AuthMode::None
        && config.auth_mode != AuthMode::OAuth2Refresh
        && config.auth_token.is_empty()
        && config.auth_secret_ref.is_empty()
    {
        return Err("Call request_secret and pass auth_secret_ref for authorization.".to_owned());
    }
    if !config.auth_secret_ref.is_empty()
        && !crate::app::voice::key_store::has_source_secret(&config.auth_secret_ref)
    {
        return Err("The referenced secret is not saved. Call request_secret first.".to_owned());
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

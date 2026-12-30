//! Настройка моделей, исполнителей и работы.

use super::*;
use crate::app::claude::{ClaudeAccess, ClaudeLink};
use crate::app::sidebar::state::{NodeAgentConfig, NodeEntityKind};

pub(super) fn configure_model(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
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

/// Кто нанимает: Отдел-агент. Имя подставляет комната, из команды оно не принимается.
pub(in super::super) const GIVER: &str = "giver";

/// Нанимает сотрудника целиком: Claude, доступ и плагины. Больше, чем есть у самого, никто не даёт,
/// а внешний помощник без своей комнаты даёт только чтение. Автопилот включает человек.
fn hire(app: &PolygramApp, params: &JsonValue, config: &mut NodeAgentConfig) -> Result<(), String> {
    let giver = params
        .get(GIVER)
        .and_then(JsonValue::as_str)
        .map(|id| app.sidebar.node_config(id).claude)
        .filter(|claude| claude.enabled)
        .unwrap_or_default();
    match optional_str(params, "entity")?.as_deref() {
        Some("claude") => {
            config.entity = NodeEntityKind::Agent;
            if !config.claude.enabled {
                // Прежние разрешения давали другому исполнителю.
                let old = std::mem::take(&mut config.claude);
                config.claude = ClaudeLink {
                    enabled: true,
                    folder: old.folder,
                    server_folder: old.server_folder,
                    daily_limit: old.daily_limit,
                    ..ClaudeLink::default()
                };
            }
        }
        Some(entity) => {
            config.entity = NodeEntityKind::from_code(entity)?;
            config.claude.enabled = false;
        }
        None => {}
    }
    let wanted = optional_str(params, "access")?;
    let plugins = params.get("plugins").filter(|plugins| !plugins.is_null());
    if (wanted.is_some() || plugins.is_some()) && !config.claude.enabled {
        return Err(
            "Доступ и плагины бывают только у исполнителя Claude: передай entity=claude."
                .to_owned(),
        );
    }
    if let Some(wanted) = wanted {
        let access: ClaudeAccess = serde_json::from_value(json!(wanted))
            .map_err(|_| "Доступ: read, edit или auto.".to_owned())?;
        if access > giver.access {
            return Err(format!(
                "Дать можно не больше, чем есть у тебя: «{}». Больше даёт человек.",
                giver.access.title()
            ));
        }
        config.claude.access = access;
    }
    if let Some(plugins) = plugins {
        let plugins: Vec<String> = serde_json::from_value(plugins.clone())
            .map_err(|_| "plugins — список названий.".to_owned())?;
        let own = |plugin: &str| {
            giver.connections.iter().any(|known| {
                known == plugin
                    || plugin
                        .strip_prefix(known.as_str())
                        .is_some_and(|tool| tool.starts_with("__"))
            })
        };
        if let Some(foreign) = plugins.iter().find(|plugin| !own(plugin)) {
            return Err(format!(
                "Плагина «{foreign}» у тебя нет, поэтому выдать его может только человек."
            ));
        }
        config.claude.connections = plugins;
    }
    Ok(())
}

pub(super) fn configure_node(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    use crate::app::sidebar::model::SidebarTargetKind;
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
    hire(app, params, &mut config)?;
    app.check_executor(object_id, config.entity)?;
    if let Some(model) = optional_str(params, "model")? {
        config.model = model.trim().to_owned();
    }
    if let Some(accepts_calls) = optional_bool(params, "accepts_calls")? {
        config.calls_off = !accepts_calls;
    }
    app.note_config(object_id, &config);
    app.sidebar.set_node_config(object_id, config.clone());
    let resolved = app.voice.node_text_config(target_kind, &config.model);
    persistence::save_now_result(app)?;
    Ok(json!({
        "object_id": object_id,
        "entity": config.entity,
        "claude": config.claude.enabled,
        "access": config.claude.access,
        "plugins": config.claude.connections,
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

pub(super) fn configure_node_models(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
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

pub(super) fn control_execution(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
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

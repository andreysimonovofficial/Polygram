//! Настройка моделей, исполнителей и работы.

use super::*;

pub(super) fn configure_model(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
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

pub(super) fn configure_node(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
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

pub(super) fn configure_node_models(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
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

pub(super) fn control_execution(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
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

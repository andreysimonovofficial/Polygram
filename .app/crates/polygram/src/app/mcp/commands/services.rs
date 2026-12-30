//! Подключения сервисов.

use super::*;

pub(super) fn add_source(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let mut config = SourceConfig::new();
    configure_source(&mut config, params, true)?;
    let same = |source: &&SourceConfig| {
        !source.deleted && source.name.trim().to_lowercase() == config.name.to_lowercase()
    };
    if let Some(known) = app.sources.registry().sources().iter().find(same) {
        return Err(format!("Подключение «{}» уже есть: source_id {}. Продолжай с ним через update_source или authorize_source. Для второго аккаунта дай другое название.", known.name, known.id));
    }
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

pub(super) fn authorize_source(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let source_id = required_str(params, "source_id")?;
    app.sources.start_google_authorization(source_id)?;
    Ok(json!({
        "source_id": source_id,
        "authorization_started": true,
        "status": "pending"
    }))
}

pub(super) fn get_google_oauth_status(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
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

pub(super) fn request_secret(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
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

pub(super) fn update_source(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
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

pub(super) fn refresh_source(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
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

pub(super) fn bind_source_metric(
    app: &mut PolygramApp,
    params: &JsonValue,
) -> Result<JsonValue, String> {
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
    let source_id = &source_id.to_owned();
    app.bind_service_value(source_id, external_metric_id, binding.clone())?;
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

pub(super) fn configure_source(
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

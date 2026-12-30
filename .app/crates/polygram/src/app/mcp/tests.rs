//! Сквозная проверка MCP-сценария без параллельной модели карты.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use polygram_core::{Command, Direction, Engine, MetricValue, Scope};
use serde_json::{json, Value as JsonValue};

use super::commands;
use crate::app::id::unique_id;
use crate::app::persistence::{save_now_result, set_path_for_tests};
use crate::app::sources::SourcesState;
use crate::app::test_support::test_app;
use crate::app::PolygramApp;

#[test]
fn agent_builds_structure_binds_source_and_saves_workspace() {
    let directory = std::env::temp_dir().join(unique_id("polygram_mcp_test"));
    std::fs::create_dir_all(&directory).expect("create MCP test directory");
    let workspace_path = directory.join("polygram.workspace.json");
    let mut app = PolygramApp::new();
    set_path_for_tests(&mut app, workspace_path.clone());
    app.engine = Engine::new();
    app.sources = SourcesState::new();
    app.sync_canvas_from_engine();

    let embedded_key_error = commands::execute(
        &mut app,
        "add_source",
        json!({
            "name": "Небезопасный источник",
            "url": "https://example.test/events:report?key=private-value",
        }),
    )
    .expect_err("raw URL credentials must be rejected");
    assert!(!embedded_key_error.contains("private-value"));
    let direct_key_error = commands::execute(
        &mut app,
        "add_source",
        json!({
            "name": "Небезопасный источник",
            "url": "https://example.test/events:report",
            "auth_mode": "query",
            "auth_token": "private-value",
        }),
    )
    .expect_err("raw MCP secrets must be rejected");
    assert!(!direct_key_error.contains("private-value"));
    // Мост присылает незаполненные поля как null: они не мешают и доходят до проверки адреса.
    let empty_fields = commands::execute(
        &mut app,
        "add_source",
        json!({ "name": "Пустые поля", "url": "ftp://example.test", "method": null, "auth_token": null }),
    )
    .expect_err("unsupported URL scheme");
    assert!(empty_fields.contains("http://"), "{empty_fields}");
    let missing_oauth_client_id = commands::execute(
        &mut app,
        "add_source",
        json!({
            "name": "GA4",
            "url": "https://analyticsdata.googleapis.com/v1beta/properties/123:runReport",
            "method": "post",
            "auth_mode": "oauth2_refresh",
            "oauth_scope": "https://www.googleapis.com/auth/analytics.readonly",
            "auth_secret_ref": "unavailable-secret",
        }),
    )
    .expect_err("OAuth refresh requires a client ID");
    assert!(missing_oauth_client_id.contains("oauth_client_id"));

    call(
        &mut app,
        "create_object",
        json!({ "id": "media", "name": "Медиа", "kind": "department", "icon": "folder", "description": "Отдел медиа" }),
    );
    assert_eq!(app.camera_navigation.pending_focus_id(), Some("media"));
    call(
        &mut app,
        "create_object",
        json!({ "id": "youtube", "name": "YouTube", "kind": "process", "parent_id": "media", "icon": "play", "description": "YouTube канал" }),
    );
    assert_eq!(app.camera_navigation.pending_focus_id(), Some("youtube"));
    call(
        &mut app,
        "create_object",
        json!({ "id": "reporting", "name": "Отчётность", "kind": "process", "parent_id": "media", "icon": "file-text", "description": "Отчёты" }),
    );
    call(
        &mut app,
        "add_metric",
        json!({ "object_id": "youtube", "id": "views", "name": "Просмотры", "direction": "result", "unit": "просмотров", "description": "Количество просмотров" }),
    );
    call(
        &mut app,
        "add_metric",
        json!({ "object_id": "reporting", "id": "views", "name": "Просмотры", "direction": "request", "unit": "просмотров", "description": "Запрос просмотров" }),
    );
    call(
        &mut app,
        "connect_metrics",
        json!({ "from_object": "youtube", "from_entry": "views", "to_object": "reporting", "to_entry": "views" }),
    );

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind source server");
    let address = listener.local_addr().expect("source server address");
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().expect("accept source request");
            let mut buffer = [0_u8; 4096];
            let count = stream.read(&mut buffer).expect("read source request");
            let request = String::from_utf8_lossy(&buffer[..count]);
            assert!(request.to_lowercase().contains("x-token: do-not-expose"));
            let body = r#"{"views":42}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("write source response");
        }
    });
    let prompt = call(
        &mut app,
        "request_secret",
        json!({ "title": "YouTube API" }),
    );
    let secret_ref = prompt["secret_ref"]
        .as_str()
        .expect("secret reference")
        .to_owned();
    let action_id = prompt["action_id"].as_str().expect("action id").to_owned();
    let secret_provider = format!("source:{secret_ref}");
    app.sidebar.secret_inputs.insert(
        format!("secret:agent-poly:{secret_provider}"),
        "do-not-expose".to_owned(),
    );
    app.execute_chat_action(crate::app::sidebar::state::ChatAction {
        id: format!("secret:agent-poly:{secret_provider}"),
        label: "Сохранить ключ".to_owned(),
        kind: crate::app::sidebar::state::ChatActionKind::SaveSecret {
            target_id: "agent-poly".to_owned(),
            provider: secret_provider,
        },
    });
    let secret_result = call(
        &mut app,
        "get_action_result",
        json!({ "action_id": action_id }),
    );
    assert_eq!(secret_result["status"], "completed");
    assert_eq!(secret_result["secret_ref"], secret_ref);
    assert!(!secret_result.to_string().contains("do-not-expose"));

    let added = call(
        &mut app,
        "add_source",
        json!({
            "name": "YouTube API",
            "url": format!("http://{address}/metrics"),
            "auth_mode": "header",
            "auth_header": "X-Token",
            "auth_secret_ref": secret_ref,
        }),
    );
    let source_id = added["source_id"].as_str().expect("source id").to_owned();
    wait_for_source(&mut app, &source_id);
    let source = call(&mut app, "get_source", json!({ "source_id": source_id }));
    let external_metric_id = source["metrics"]
        .as_array()
        .expect("source metrics")
        .iter()
        .find(|metric| metric["path"] == "$.views")
        .and_then(|metric| metric["id"].as_str())
        .expect("views metric")
        .to_owned();
    let bound = call(
        &mut app,
        "bind_source_metric",
        json!({
            "source_id": source_id,
            "external_metric_id": external_metric_id,
            "object_id": "youtube",
            "entry_id": "views",
        }),
    );
    assert_eq!(bound["value"], json!({ "kind": "Number", "value": 42.0 }));
    server.join().expect("join source server");
    app.tick_sources();
    assert_eq!(
        call(&mut app, "get_source", json!({ "source_id": source_id }))["last_error"],
        JsonValue::Null
    );

    let workspace = call(&mut app, "get_workspace", json!({}));
    assert_eq!(workspace["objects"].as_array().map(Vec::len), Some(3));
    assert_eq!(workspace["edges"].as_array().map(Vec::len), Some(1));
    let sources_text = call(&mut app, "list_sources", json!({})).to_string();
    assert!(!sources_text.contains("do-not-expose"));
    assert!(sources_text.contains("has_auth_token"));

    save_now_result(&mut app).expect("save MCP workspace");
    let saved: JsonValue =
        serde_json::from_slice(&std::fs::read(&workspace_path).expect("read saved MCP workspace"))
            .expect("decode saved MCP workspace");
    assert!(saved["commands"].as_array().map(Vec::len).unwrap_or(0) >= 6);
    assert_eq!(
        saved["sources"]["registry"]["sources"][0]["metrics"][0]["bindings"][0]["object"],
        "youtube"
    );
    assert!(!std::fs::read_to_string(&workspace_path)
        .expect("read saved workspace")
        .contains("do-not-expose"));
    crate::app::voice::key_store::delete_source_secret(
        &secret_result["secret_ref"].as_str().unwrap(),
    )
    .expect("remove test secret");

    drop(app);
    std::fs::remove_dir_all(directory).expect("remove MCP test directory");
}

#[test]
fn agent_uses_system_ids_moves_focuses_edits_and_confirms_deletion() {
    let directory = std::env::temp_dir().join(unique_id("polygram_agent_actions_test"));
    std::fs::create_dir_all(&directory).expect("create action test directory");
    let mut app = PolygramApp::new();
    set_path_for_tests(&mut app, directory.join("polygram.workspace.json"));
    app.engine = Engine::new();
    app.sources = SourcesState::new();
    app.sync_canvas_from_engine();

    let created = call(
        &mut app,
        "create_object",
        json!({ "name": "YouTube", "kind": "process", "icon": "play", "description": "YouTube процесс" }),
    );
    let object_id = created["id"].as_str().unwrap();
    assert!(
        object_id.len() == 3
            && object_id
                .chars()
                .all(|character| character.is_ascii_digit())
    );
    assert_eq!(app.selected_objects, vec![object_id.to_owned()]);
    call(
        &mut app,
        "create_object",
        json!({ "id": "marketing", "name": "Маркетинг", "kind": "department", "icon": "briefcase", "description": "Отдел маркетинга" }),
    );
    let moved = call(
        &mut app,
        "move_object",
        json!({ "object_id": object_id, "parent_id": "marketing" }),
    );
    assert_eq!(moved["parent_id"], "marketing");
    assert_eq!(app.camera_navigation.pending_focus_id(), Some(object_id));
    call(
        &mut app,
        "focus_object",
        json!({ "object_id": "marketing" }),
    );
    assert_eq!(app.camera_navigation.pending_focus_id(), Some("marketing"));
    assert_eq!(app.selected_objects, vec!["marketing".to_owned()]);

    let metric = call(
        &mut app,
        "add_metric",
        json!({ "object_id": object_id, "name": "Просмотры", "direction": "result", "description": "Описание просмотров" }),
    );
    assert_eq!(metric["entry_id"], "Просмотры");
    assert_eq!(metric["name"], "Просмотры");
    assert_eq!(app.camera_navigation.pending_focus_id(), Some(object_id));
    call(
        &mut app,
        "update_metric",
        json!({ "object_id": object_id, "entry_id": "Просмотры", "name": "Просмотры видео", "unit": "просмотров", "value": 42 }),
    );
    let workspace = call(&mut app, "get_workspace", json!({}));
    let process = workspace["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["id"] == object_id)
        .unwrap();
    assert_eq!(process["parent_id"], "marketing");
    assert_eq!(process["results"][0]["id"], "Просмотры");
    assert_eq!(process["results"][0]["name"], "Просмотры видео");
    assert_eq!(process["results"][0]["value"]["value"], 42.0);

    // Так MCP-клиент присылает правку одного поля: остальные приходят пустыми.
    call(
        &mut app,
        "update_metric",
        json!({ "object_id": object_id, "entry_id": "Просмотры", "name": null, "unit": null, "value": null, "required": null, "fact": null, "max": 90, "clear": null }),
    );
    let (_, entry_ix) = app.engine.find_entry(object_id, "Просмотры").unwrap();
    assert_eq!(
        app.engine.values().value[entry_ix.idx()],
        MetricValue::Number(42.0)
    );
    assert_eq!(
        app.engine.values().max[entry_ix.idx()],
        Some(MetricValue::Number(90.0))
    );
    call(
        &mut app,
        "update_metric",
        json!({ "object_id": object_id, "entry_id": "Просмотры", "clear": ["max"] }),
    );
    assert_eq!(
        app.engine.values().value[entry_ix.idx()],
        MetricValue::Number(42.0)
    );
    assert_eq!(app.engine.values().max[entry_ix.idx()], None);
    let workspace = call(&mut app, "get_workspace", json!({}));
    assert!(workspace.to_string().contains("Просмотры видео"));
    for wrong in [
        json!({ "object_id": object_id, "entry_id": "Просмотры", "clear": ["name"] }),
        json!({ "object_id": object_id, "entry_id": "Просмотры", "value": 1, "clear": ["value"] }),
        json!({ "object_id": object_id, "entry_id": "Просмотры", "value": null }),
    ] {
        assert!(commands::execute(&mut app, "update_metric", wrong).is_err());
    }
    call(
        &mut app,
        "add_metric",
        json!({ "object_id": object_id, "name": "Бюджет", "direction": "request", "description": "Сколько нужно" }),
    );
    let own = json!({ "object_id": object_id, "entry_id": "Бюджет", "value": 5 });
    assert!(commands::execute(&mut app, "update_metric", own)
        .unwrap_err()
        .contains("по связи"));
    call(
        &mut app,
        "update_metric",
        json!({ "object_id": object_id, "entry_id": "Бюджет", "required": 5 }),
    );

    call(
        &mut app,
        "focus_object",
        json!({"object_id": object_id, "direction": "result"}),
    );
    assert_eq!(
        app.selected_container,
        Some((object_id.to_owned(), Direction::Result))
    );
    assert!(app.highlighted_metric.is_none());
    call(
        &mut app,
        "focus_object",
        json!({"object_id": object_id, "direction": "result", "entry_id": "Просмотры"}),
    );
    assert_eq!(
        app.highlighted_metric,
        Some((
            object_id.to_owned(),
            Direction::Result,
            "Просмотры".to_owned()
        ))
    );
    assert_eq!(app.selected_container, None);
    assert_eq!(app.camera_navigation.pending_focus_id(), Some(object_id));
    assert!(commands::execute(
        &mut app,
        "focus_object",
        json!({"object_id": object_id, "direction": "result", "entry_id": "missing"}),
    )
    .is_err());

    let pending = call(
        &mut app,
        "delete_metric",
        json!({ "object_id": object_id, "entry_id": "Просмотры" }),
    );
    let action_id = pending["action_id"].as_str().unwrap();
    assert_eq!(pending["status"], "pending");
    assert!(app.engine.find_entry(object_id, "Просмотры").is_ok());
    crate::app::actions::resolve_for_tests(&mut app, false);
    assert_eq!(
        call(
            &mut app,
            "get_action_result",
            json!({ "action_id": action_id })
        )["status"],
        "cancelled"
    );
    assert!(app.engine.find_entry(object_id, "Просмотры").is_ok());

    let pending = call(
        &mut app,
        "delete_metric",
        json!({ "object_id": object_id, "entry_id": "Просмотры" }),
    );
    crate::app::actions::resolve_for_tests(&mut app, true);
    assert_eq!(
        call(
            &mut app,
            "get_action_result",
            json!({ "action_id": pending["action_id"] })
        )["status"],
        "completed"
    );
    assert!(app.engine.find_entry(object_id, "Просмотры").is_err());

    call(
        &mut app,
        "delete_objects",
        json!({ "object_ids": [object_id, "marketing"] }),
    );
    crate::app::actions::resolve_for_tests(&mut app, true);
    let workspace = call(&mut app, "get_workspace", json!({}));
    assert!(workspace["objects"].as_array().unwrap().is_empty());

    drop(app);
    std::fs::remove_dir_all(directory).expect("remove action test directory");
}

#[test]
fn descriptions_are_readable_writable_and_direction_safe_through_mcp() {
    let directory = std::env::temp_dir().join(unique_id("polygram_mcp_descriptions_test"));
    std::fs::create_dir_all(&directory).expect("create descriptions test directory");
    let workspace_path = directory.join("polygram.workspace.json");
    let mut app = PolygramApp::new();
    set_path_for_tests(&mut app, workspace_path.clone());
    app.engine = Engine::new();
    app.sources = SourcesState::new();
    app.sync_canvas_from_engine();

    call(
        &mut app,
        "create_object",
        json!({ "id": "department", "name": "Отдел", "kind": "department", "icon": "folder", "description": "Тестовый отдел" }),
    );
    call(
        &mut app,
        "create_object",
        json!({ "id": "process", "name": "Процесс", "kind": "process", "parent_id": "department", "icon": "play", "description": "Тестовый процесс" }),
    );
    call(
        &mut app,
        "add_metric",
        json!({ "object_id": "process", "id": "shared", "name": "Показатель", "direction": "result", "unit": "шт.", "description": "Тестовый показатель" }),
    );
    let (_, result_entry_ix) = app
        .engine
        .find_entry("process", "shared")
        .expect("result entry");
    let metric_def = app
        .engine
        .hierarchy()
        .object_metric(result_entry_ix)
        .metric_def;
    let metric_def = app.engine.hierarchy().metric_def(metric_def).ext_id.clone();
    app.engine
        .apply(
            Scope::Root,
            Command::AddMetricEntry {
                object: "process".to_owned(),
                dir: Direction::Request,
                id: Some("shared".to_owned()),
                metric_def,
                name: "Показатель запроса".to_owned(),
                value: MetricValue::Null,
                required: MetricValue::Number(1.0),
                max: None,
                fact: MetricValue::Null,
            },
        )
        .expect("add same-id request metric");
    app.sync_canvas_from_engine();

    call(
        &mut app,
        "set_description",
        json!({ "object_id": "department", "description": "Контекст отдела" }),
    );
    call(
        &mut app,
        "set_description",
        json!({ "object_id": "process", "entry_id": "shared", "direction": "result", "description": "Доказательство" }),
    );
    call(
        &mut app,
        "set_description",
        json!({ "object_id": "process", "entry_id": "shared", "direction": "request", "description": "Условие" }),
    );
    let workspace = call(&mut app, "get_workspace", json!({}));
    let department = workspace["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["id"] == "department")
        .unwrap();
    assert_eq!(department["description"], "Контекст отдела");
    let process = workspace["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["id"] == "process")
        .unwrap();
    assert_eq!(process["results"][0]["description"], "Доказательство");
    assert_eq!(process["requests"][0]["description"], "Условие");
    assert_eq!(process["requests"][0]["id"], process["results"][0]["id"]);
    assert_ne!(
        process["requests"][0]["direction"],
        process["results"][0]["direction"]
    );

    assert!(commands::execute(
        &mut app,
        "set_description",
        json!({ "object_id": "process", "entry_id": "shared", "description": "Нет направления" })
    )
    .is_err());
    assert!(commands::execute(&mut app, "set_description", json!({ "object_id": "process", "direction": "result", "description": "Лишнее направление" })).is_err());
    save_now_result(&mut app).expect("save descriptions");
    let saved = std::fs::read_to_string(&workspace_path).expect("read descriptions workspace");
    assert!(saved.contains("set_object_description"));
    assert!(saved.contains("set_entry_description"));
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove descriptions test directory");
}

#[test]
fn model_provider_and_capability_are_configured_explicitly() {
    let (mut app, directory) = test_app("mcp_model_provider_configuration");
    let result = call(
        &mut app,
        "configure_model",
        json!({"capability": "image", "provider": "gemini", "model": "gemini-3.1-flash-image"}),
    );
    assert_eq!(result["saved"], true);
    assert_eq!(
        app.voice
            .selected_model(crate::app::voice::ModelCapability::Image),
        "gemini-3.1-flash-image"
    );
    call(
        &mut app,
        "configure_model",
        json!({"capability": "video", "provider": "litellm", "model": "local/video", "base_url": "http://127.0.0.1:4000"}),
    );
    assert_eq!(
        app.voice
            .provider(crate::app::voice::ModelCapability::Video),
        crate::app::voice::ModelProvider::LiteLlm
    );
    assert_eq!(
        app.voice
            .selected_model(crate::app::voice::ModelCapability::Video),
        "local/video"
    );
    call(
        &mut app,
        "configure_model",
        json!({"capability": "image", "provider": "litellm", "model": "black-forest-labs/flux.2-klein-4b"}),
    );
    assert_eq!(
        app.voice.litellm_base_url(),
        crate::app::voice::DEFAULT_LITELLM_BASE_URL
    );
    call(
        &mut app,
        "send_message",
        json!({"target_id": "agent-poly", "text": "Проверка чата", "event_id": "message-1"}),
    );
    assert!(commands::execute(
        &mut app,
        "send_message",
        json!({"target_id": "agent-poly", "text": "Дубликат", "event_id": "message-1"}),
    )
    .is_err());
    assert!(app.sidebar.chats["agent-poly"]
        .iter()
        .any(|message| message.text == "Проверка чата"));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn poly_changes_settings_with_a_card_and_cannot_answer_for_the_person() {
    use crate::app::guide::{Setting, Stage};
    use crate::app::sidebar::state::ChatWidget;

    let (mut app, directory) = test_app("mcp_poly_settings");
    let node = call(&mut app, "create_object", json!({ "name": "Сайт", "entity": "me", "kind": "process", "icon": "globe", "description": "Сайт" }))["id"].as_str().unwrap().to_owned();
    let cards = |app: &PolygramApp| -> Vec<(Setting, Stage)> {
        let messages = app.sidebar.chats.get("agent-poly").into_iter().flatten();
        messages
            .flat_map(|message| &message.widgets)
            .filter_map(|widget| match widget {
                ChatWidget::Change(change) => Some((change.setting, change.stage)),
                _ => None,
            })
            .collect()
    };
    let poly = |app: &mut PolygramApp, method: &str, mut params: JsonValue| {
        params["agent_node"] = json!("agent-poly");
        commands::execute(app, method, params)
    };
    let done = poly(
        &mut app,
        "change_setting",
        json!({ "setting": "map_background", "value": "#1a1a1a" }),
    )
    .unwrap();
    assert_eq!(done["changed"], true);
    let model = app
        .voice
        .selected_model(crate::app::voice::ModelCapability::Text)
        .to_owned();
    let asked = poly(
        &mut app,
        "configure_model",
        json!({ "capability": "text", "provider": "gemini", "model": "gemini-other" }),
    )
    .unwrap();
    assert_eq!(asked["waits_for_person"], true);
    assert_eq!(
        app.voice
            .selected_model(crate::app::voice::ModelCapability::Text),
        model,
        "до «Да» ничего не меняется"
    );
    let both = poly(
        &mut app,
        "configure_node",
        json!({ "object_id": node, "entity": "agent", "accepts_calls": false }),
    )
    .unwrap();
    assert_eq!(both["changes"].as_array().unwrap().len(), 2);
    assert_eq!(
        app.sidebar.node_config(&node).entity,
        crate::app::sidebar::state::NodeEntityKind::Me
    );
    assert!(app.sidebar.node_config(&node).calls_off);
    assert_eq!(
        cards(&app),
        [
            (Setting::MapBackground, Stage::Done),
            (Setting::Model, Stage::Asked),
            (Setting::Executor, Stage::Asked),
            (Setting::AcceptsCalls, Stage::Done)
        ]
    );
    for (setting, value) in [("autopilot", "on"), ("access", "commands"), ("key", "x")] {
        assert!(
            poly(
                &mut app,
                "change_setting",
                json!({ "setting": setting, "object_id": node, "value": value })
            )
            .is_err(),
            "{setting} меняет только человек"
        );
    }
    assert_eq!(
        poly(&mut app, "show_place", json!({ "place": "backups" })).unwrap()["shown"],
        true
    );
    // Чужим помощникам и агентам узлов показ и настройки недоступны.
    for params in [
        json!({ "place": "backups" }),
        json!({ "place": "backups", "agent_node": node }),
    ] {
        assert!(commands::execute(&mut app, "show_place", params).is_err());
    }
    assert!(commands::execute(
        &mut app,
        "change_setting",
        json!({ "setting": "autostart", "value": "on" })
    )
    .is_err());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn poly_configures_node_entities_models_and_routes_messages() {
    let (mut app, directory) = test_app("mcp_node_agents");
    call(
        &mut app,
        "create_object",
        json!({"name": "Отдел", "kind": "department", "icon": "folder", "description": "Тестовый отдел"}),
    );
    let department_id = call(&mut app, "get_workspace", json!({}))["objects"][0]["id"]
        .as_str()
        .expect("department id")
        .to_owned();
    call(
        &mut app,
        "create_object",
        json!({"name": "Процесс", "kind": "process", "parent_id": department_id, "icon": "play", "description": "Тестовый процесс"}),
    );
    let process_id = call(&mut app, "get_workspace", json!({}))["objects"][1]["id"]
        .as_str()
        .expect("process id")
        .to_owned();
    let created = &call(&mut app, "get_workspace", json!({}))["objects"][1];
    assert_eq!(
        created["entity"], "department",
        "процесс выполняет агент отдела, а не человек"
    );
    assert_eq!(
        call(&mut app, "get_workspace", json!({}))["objects"][0]["entity"],
        "agent"
    );
    let agent = call(
        &mut app,
        "create_object",
        json!({"name": "Робот", "kind": "process", "entity": "agent", "icon": "bot", "description": "Работает сам"}),
    );
    assert_eq!(agent["entity"], "agent");
    call(
        &mut app,
        "configure_node_models",
        json!({"process_model": "litellm:process-default"}),
    );
    let configured = call(
        &mut app,
        "configure_node",
        json!({"object_id": process_id, "entity": "human", "model": ""}),
    );
    assert_eq!(configured["entity"], "human");
    assert_eq!(configured["effective_model"], "process-default");
    assert_eq!(configured["provider"], "lite_llm");
    assert_eq!(configured["source"], "node_type");

    let routed = call(
        &mut app,
        "send_message",
        json!({
            "source_id": department_id,
            "target_id": process_id,
            "text": "Задача отдела",
            "event_id": "department-task-1",
            "hop": 0,
        }),
    );
    assert_eq!(routed["saved"], true);
    assert_eq!(routed["reply_queued"], false);
    let message = &app.sidebar.chats[&process_id][0];
    assert_eq!(message.source_name.as_deref(), Some("Отдел"));
    assert_eq!(message.text, "Задача отдела");
    assert!(app.sidebar.awaiting_human_reply(&process_id));

    drop(app);
    std::fs::remove_dir_all(directory).expect("remove node MCP test directory");
}

#[test]
fn mcp_route_reports_reply_error_instead_of_fake_reply_queued() {
    use crate::app::sidebar::state::{NodeAgentConfig, NodeEntityKind};
    use polygram_core::{Command, NodeKind};

    let (mut app, directory) = test_app("mcp_reply_error");
    call(
        &mut app,
        "create_object",
        json!({"name": "Отдел", "kind": "department", "icon": "folder", "description": "Тестовый отдел"}),
    );
    let department_id = call(&mut app, "get_workspace", json!({}))["objects"][0]["id"]
        .as_str()
        .expect("department id")
        .to_owned();
    call(
        &mut app,
        "create_object",
        json!({"name": "Процесс", "kind": "process", "parent_id": department_id, "icon": "play", "description": "Тестовый процесс"}),
    );
    let process_id = call(&mut app, "get_workspace", json!({}))["objects"][1]["id"]
        .as_str()
        .expect("process id")
        .to_owned();

    app.voice.set_text_model(String::new());
    app.sidebar.set_node_config(
        &process_id,
        NodeAgentConfig {
            entity: NodeEntityKind::Agent,
            model: String::new(),
            ..Default::default()
        },
    );

    let routed = call(
        &mut app,
        "send_message",
        json!({
            "source_id": department_id,
            "target_id": process_id,
            "text": "Задача",
            "event_id": "department-task-1",
            "hop": 0,
        }),
    );
    assert_eq!(routed["saved"], true);
    assert_eq!(routed["reply_queued"], false);
    assert!(routed["reply_error"].as_str().unwrap().contains("модель"));
    assert_eq!(app.sidebar.chats[&process_id][0].text, "Задача");

    drop(app);
    std::fs::remove_dir_all(directory).expect("remove reply-error MCP test directory");
}

#[test]
fn google_oauth_source_can_be_created_before_user_consent() {
    let mut app = PolygramApp::new();
    app.sources = SourcesState::new();

    let result = commands::execute(
        &mut app,
        "add_source",
        json!({
            "name": "GA4",
            "url": "https://analyticsadmin.googleapis.com/v1beta/accountSummaries",
            "method": "get",
            "auth_mode": "oauth2_refresh",
            "oauth_client_id": "desktop-client.apps.googleusercontent.com",
            "oauth_scope": "https://www.googleapis.com/auth/analytics.readonly",
        }),
    )
    .expect("create an OAuth source before consent");

    assert_eq!(result["authorization_required"], true);
    assert_eq!(result["started"], false);
    let source_id = result["source_id"].as_str().expect("source id");
    let status = commands::execute(
        &mut app,
        "get_google_oauth_status",
        json!({"source_id": source_id}),
    )
    .expect("read OAuth status");
    assert_eq!(status["status"], "not_started");
}

fn call(app: &mut PolygramApp, method: &str, params: JsonValue) -> JsonValue {
    commands::execute(app, method, params)
        .unwrap_or_else(|error| panic!("{method} failed: {error}"))
}

fn wait_for_source(app: &mut PolygramApp, source_id: &str) {
    let started = Instant::now();
    loop {
        app.tick_sources();
        let source = call(app, "get_source", json!({ "source_id": source_id }));
        if source["in_flight"] == false {
            assert_eq!(source["last_error"], JsonValue::Null);
            return;
        }
        if started.elapsed() > Duration::from_secs(5) {
            panic!("source did not finish in time");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Отдел на Claude нанимает сотрудника целиком, но прав сверх своих не раздаёт и себе их не добавляет.
#[test]
fn a_department_hires_with_no_more_rights_than_its_own() {
    use crate::app::claude::ClaudeAccess;
    let (mut app, directory) = test_app("mcp_hire");
    let department = call(&mut app, "create_object", json!({ "name": "Рост", "kind": "department", "entity": "claude", "icon": "rocket", "description": "Рост" }))["id"].as_str().unwrap().to_owned();
    let worker = call(&mut app, "create_object", json!({ "name": "Письма", "kind": "process", "parent_id": department, "icon": "mail", "description": "Письма" }))["id"].as_str().unwrap().to_owned();
    let mut config = app.sidebar.node_config(&department);
    assert!(
        config.claude.enabled
            && config.claude.access == ClaudeAccess::Read
            && !config.claude.autopilot
    );
    (config.claude.access, config.claude.connections) =
        (ClaudeAccess::Edit, vec!["Gmail".to_owned()]);
    app.sidebar.set_node_config(&department, config);
    let hire = |app: &mut PolygramApp, by: Option<&str>, node: &str, access: &str, plugin: &str| {
        let mut params = json!({ "object_id": node, "entity": "claude", "access": access, "plugins": [plugin], "giver": department });
        if let Some(by) = by {
            params["agent_node"] = json!(by);
        }
        commands::execute(app, "configure_node", params)
    };
    let done = hire(
        &mut app,
        Some(&department),
        &worker,
        "edit",
        "Gmail__search_threads",
    )
    .unwrap();
    assert_eq!(
        (&done["claude"], &done["access"], &done["plugins"][0]),
        (
            &json!(true),
            &json!("edit"),
            &json!("Gmail__search_threads")
        )
    );
    assert!(
        hire(&mut app, Some(&department), &worker, "auto", "Gmail").is_err(),
        "больше своего"
    );
    assert!(
        hire(&mut app, Some(&department), &worker, "edit", "Calendly").is_err(),
        "чужой плагин"
    );
    assert!(
        hire(&mut app, Some(&department), &department, "edit", "Gmail").is_err(),
        "себе"
    );
    assert!(
        hire(&mut app, None, &worker, "edit", "Gmail").is_err(),
        "внешний помощник не выдаёт себя за отдел"
    );
    assert_eq!(
        app.sidebar.node_config(&worker).claude.access,
        ClaudeAccess::Edit,
        "отказ ничего не меняет"
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

/// Цепочка из эфира целиком, теми же командами, что у Поли: Финансы → Продукт → Лиды → Продажи.
#[test]
fn poly_builds_finance_product_leads_and_sales() {
    let (mut app, directory) = test_app("mcp_chain");
    let node = |app: &mut PolygramApp, id: &str, kind: &str, parent: Option<&str>| {
        call(
            app,
            "create_object",
            json!({ "id": id, "name": id, "kind": kind, "parent_id": parent, "icon": "folder", "description": id }),
        );
    };
    let metric = |app: &mut PolygramApp,
                  node: &str,
                  id: &str,
                  direction: &str,
                  kind: &str,
                  unit: &str| {
        call(
            app,
            "add_metric",
            json!({ "object_id": node, "id": id, "name": id, "direction": direction, "kind": kind, "unit": unit, "description": id }),
        );
    };
    let set = |app: &mut PolygramApp, node: &str, id: &str, fields: JsonValue| {
        let mut params = json!({ "object_id": node, "entry_id": id });
        params
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        commands::execute(app, "update_metric", params)
    };
    let link = |app: &mut PolygramApp, from: (&str, &str), to: (&str, &str)| {
        call(
            app,
            "connect_metrics",
            json!({ "from_object": from.0, "from_entry": from.1, "to_object": to.0, "to_entry": to.1 }),
        );
    };
    for (department, processes) in [
        ("Финансы", vec!["Карта", "Курсы", "Бюджет"]),
        ("Продукт", vec!["Релиз"]),
        ("Рост", vec!["Лиды", "Продажи"]),
    ] {
        node(&mut app, department, "department", None);
        processes
            .into_iter()
            .for_each(|process| node(&mut app, process, "process", Some(department)));
    }
    metric(&mut app, "Карта", "Баланс карты", "result", "number", "$");
    metric(&mut app, "Курсы", "Курс доллара", "result", "number", "₴");
    metric(&mut app, "Бюджет", "Деньги", "request", "number", "₴");
    metric(&mut app, "Бюджет", "На продукт", "result", "number", "₴");
    metric(&mut app, "Релиз", "На продукт", "request", "number", "₴");
    metric(&mut app, "Релиз", "Версия", "result", "text", "");
    metric(&mut app, "Лиды", "Версия", "request", "text", "");
    metric(&mut app, "Лиды", "Заявки", "result", "number", "заявок");
    metric(&mut app, "Продажи", "Заявки", "request", "number", "заявок");
    metric(&mut app, "Продажи", "Сделки", "result", "number", "сделок");
    link(&mut app, ("Бюджет", "На продукт"), ("Релиз", "На продукт"));
    link(&mut app, ("Релиз", "Версия"), ("Лиды", "Версия"));
    link(&mut app, ("Лиды", "Заявки"), ("Продажи", "Заявки"));
    set(
        &mut app,
        "Бюджет",
        "Деньги",
        json!({ "formula": "Баланс карты (Карта) * Курс доллара (Курсы)" }),
    )
    .unwrap();
    for (node, id, value) in [
        ("Карта", "Баланс карты", json!(1000)),
        ("Курсы", "Курс доллара", json!(42)),
        ("Бюджет", "На продукт", json!(20000)),
        ("Релиз", "Версия", json!("0.1.18")),
        ("Лиды", "Заявки", json!(40)),
        ("Продажи", "Сделки", json!(2)),
    ] {
        set(&mut app, node, id, json!({ "value": value }))
            .unwrap_or_else(|error| panic!("{id}: {error}"));
    }
    let value = |app: &PolygramApp, node: &str, id: &str| {
        let object = app
            .canvas
            .objects
            .iter()
            .find(|object| object.id == node)
            .unwrap();
        object
            .requests
            .iter()
            .find(|entry| entry.name == id)
            .unwrap()
            .value
            .clone()
    };
    let number = |value: f64| polygram_core::MetricValue::Number(value);
    assert_eq!(
        value(&app, "Бюджет", "Деньги"),
        number(42_000.0),
        "формула в Запросе"
    );
    assert_eq!(value(&app, "Релиз", "На продукт"), number(20_000.0));
    assert_eq!(
        value(&app, "Лиды", "Версия"),
        polygram_core::MetricValue::Text("0.1.18".to_owned())
    );
    assert_eq!(value(&app, "Продажи", "Заявки"), number(40.0));
    let map = call(&mut app, "get_workspace", json!({}));
    assert_eq!(map["edges"].as_array().map(Vec::len), Some(3));
    for object in map["objects"].as_array().unwrap() {
        assert_ne!(
            object["entity"], "me",
            "никакой узел не ждёт человека: {}",
            object["name"]
        );
    }
    let places: Vec<_> = app
        .canvas
        .objects
        .iter()
        .filter(|object| object.kind == polygram_core::NodeKind::Process)
        .map(|object| object.rect)
        .collect();
    for (index, one) in places.iter().enumerate() {
        for other in &places[index + 1..] {
            assert!(
                one.x + one.w <= other.x
                    || other.x + other.w <= one.x
                    || one.y + one.h <= other.y
                    || other.y + other.h <= one.y,
                "процессы не лежат друг на друге"
            );
        }
    }
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

/// Узел с карты убирают, а подключение остаётся: его ключ и числа нужны другим.
#[test]
fn deleting_a_node_keeps_the_connection() {
    let (mut app, directory) = test_app("mcp_delete_keeps_source");
    call(
        &mut app,
        "create_object",
        json!({ "id": "card", "name": "Карта", "kind": "process", "icon": "wallet", "description": "Карта" }),
    );
    call(
        &mut app,
        "add_source",
        json!({ "name": "Monobank", "url": "http://127.0.0.1:9/personal" }),
    );
    app.apply_cmd(polygram_core::Command::RemoveObject {
        object: "card".to_owned(),
    });
    assert!(app.canvas.objects.is_empty());
    assert_eq!(
        call(&mut app, "list_sources", json!({}))["sources"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

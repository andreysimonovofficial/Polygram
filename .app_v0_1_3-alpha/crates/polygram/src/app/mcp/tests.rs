//! Сквозная проверка MCP-сценария без параллельной модели карты.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use polygram_core::{Direction, Engine};
use serde_json::{Value as JsonValue, json};

use super::commands;
use crate::app::PolygramApp;
use crate::app::persistence::{save_now_result, set_path_for_tests};
use crate::app::sources::SourcesState;
use crate::app::sources::model::unique_id;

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

    call(
        &mut app,
        "create_object",
        json!({ "id": "media", "name": "Медиа", "kind": "department" }),
    );
    assert_eq!(app.camera_navigation.pending_focus_id(), Some("media"));
    call(
        &mut app,
        "create_object",
        json!({ "id": "youtube", "name": "YouTube", "kind": "process", "parent_id": "media" }),
    );
    assert_eq!(app.camera_navigation.pending_focus_id(), Some("youtube"));
    call(
        &mut app,
        "create_object",
        json!({ "id": "reporting", "name": "Отчётность", "kind": "process", "parent_id": "media" }),
    );
    call(
        &mut app,
        "add_metric",
        json!({ "object_id": "youtube", "id": "views", "name": "Просмотры", "direction": "result", "unit": "просмотров" }),
    );
    call(
        &mut app,
        "add_metric",
        json!({ "object_id": "reporting", "id": "views_needed", "name": "Нужные просмотры", "direction": "request", "unit": "просмотров" }),
    );
    call(
        &mut app,
        "connect_metrics",
        json!({ "from_object": "youtube", "from_entry": "views", "to_object": "reporting", "to_entry": "views_needed" }),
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
    let added = call(
        &mut app,
        "add_source",
        json!({
            "name": "YouTube API",
            "url": format!("http://{address}/metrics"),
            "auth_mode": "header",
            "auth_header": "X-Token",
            "auth_token": "do-not-expose",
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
    wait_for_source(&mut app, &source_id);
    server.join().expect("join source server");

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
        json!({ "name": "YouTube", "kind": "process" }),
    );
    let object_id = created["id"].as_str().unwrap();
    assert!(object_id.len() == 3 && object_id.chars().all(|character| character.is_ascii_digit()));
    assert_eq!(app.selected_objects, vec![object_id.to_owned()]);
    call(
        &mut app,
        "create_object",
        json!({ "id": "marketing", "name": "Маркетинг", "kind": "department" }),
    );
    let moved = call(
        &mut app,
        "move_object",
        json!({ "object_id": object_id, "parent_id": "marketing" }),
    );
    assert_eq!(moved["parent_id"], "marketing");
    assert_eq!(app.camera_navigation.pending_focus_id(), Some(object_id));
    call(&mut app, "focus_object", json!({ "object_id": "marketing" }));
    assert_eq!(app.camera_navigation.pending_focus_id(), Some("marketing"));
    assert_eq!(app.selected_objects, vec!["marketing".to_owned()]);

    let metric = call(
        &mut app,
        "add_metric",
        json!({ "object_id": object_id, "name": "Просмотры", "direction": "result" }),
    );
    assert_eq!(metric["entry_id"], "Просмотры");
    assert_eq!(metric["name"], "Просмотры");
    call(
        &mut app,
        "update_metric",
        json!({ "object_id": object_id, "entry_id": "Просмотры", "name": "Просмотры видео", "unit": "просмотров", "value": 42 }),
    );
    let workspace = call(&mut app, "get_workspace", json!({}));
    let process = workspace["objects"].as_array().unwrap().iter().find(|object| object["id"] == object_id).unwrap();
    assert_eq!(process["parent_id"], "marketing");
    assert_eq!(process["results"][0]["id"], "Просмотры");
    assert_eq!(process["results"][0]["name"], "Просмотры видео");
    assert_eq!(process["results"][0]["value"]["value"], 42.0);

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
        Some((object_id.to_owned(), Direction::Result, "Просмотры".to_owned()))
    );
    assert_eq!(app.selected_container, None);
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
    assert_eq!(call(&mut app, "get_action_result", json!({ "action_id": action_id }))["status"], "cancelled");
    assert!(app.engine.find_entry(object_id, "Просмотры").is_ok());

    let pending = call(
        &mut app,
        "delete_metric",
        json!({ "object_id": object_id, "entry_id": "Просмотры" }),
    );
    crate::app::actions::resolve_for_tests(&mut app, true);
    assert_eq!(call(&mut app, "get_action_result", json!({ "action_id": pending["action_id"] }))["status"], "completed");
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

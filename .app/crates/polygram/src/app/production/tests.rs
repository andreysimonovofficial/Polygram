use std::time::Instant;

use super::{
    artifact_io::validate_png,
    model::{ActiveRunRecord, Artifact, ArtifactStage, ArtifactStatus},
    state::ActiveRun,
    ProductionControl,
};
use crate::app::{
    persistence::WorkspaceSnapshot, sidebar::state::ChatWidget, test_support::test_app,
    voice::ModelCapability, PolygramApp,
};
use polygram_core::{Direction, MetricValue, NodeKind, StatusCode};

fn crystal_ids(result: &serde_json::Value) -> (String, String, String, String) {
    (
        result["enterprise_id"].as_str().unwrap().to_owned(),
        result["processes"]["mining"].as_str().unwrap().to_owned(),
        result["processes"]["packaging"]
            .as_str()
            .unwrap()
            .to_owned(),
        result["processes"]["storage"].as_str().unwrap().to_owned(),
    )
}

fn fact(app: &PolygramApp, process: &str, entry: &str, direction: Direction) -> MetricValue {
    let (_, ix) = app
        .engine
        .find_entry_in_direction(process, entry, direction)
        .unwrap();
    app.engine.values().value[ix.idx()].clone()
}

#[test]
fn invalid_manifest_is_rejected_before_engine_mutation() {
    let (mut app, directory) = test_app("crystal_invalid_manifest");
    let manifest = include_str!("../../../../../templates/crystal_production.json")
        .replace("crystal_mining", "unknown_execution_kind");
    let revision = app.engine.rev();
    assert!(app.apply_template_document(&manifest).is_err());
    assert_eq!(app.engine.rev(), revision);
    assert!(app.engine.command_journal().is_empty());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn template_builds_live_topology_and_persistent_actions() {
    let (mut app, directory) = test_app("crystal_template_topology");
    let result = app
        .apply_template("crystal_production")
        .expect("apply crystal template");
    let (enterprise, mining, packaging, storage) = crystal_ids(&result);
    assert_eq!(
        app.canvas
            .objects
            .iter()
            .filter(|object| matches!(object.kind, NodeKind::Department | NodeKind::Process))
            .count(),
        4
    );
    assert_eq!(app.canvas.edges.len(), 2);
    assert!(app.production.data.paused.contains(&enterprise));
    for icon in ["factory", "pickaxe", "package", "warehouse"] {
        assert!(
            egui_lucide::Lucide::from_name(icon).is_some(),
            "unknown Lucide icon: {icon}"
        );
    }
    let enterprise_object = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == enterprise)
        .expect("enterprise object");
    assert_eq!(enterprise_object.icon, "factory");
    assert!(!enterprise_object.description.is_empty());
    for (id, icon) in [
        (&mining, "pickaxe"),
        (&packaging, "package"),
        (&storage, "warehouse"),
    ] {
        let process = app
            .canvas
            .objects
            .iter()
            .find(|object| object.id == *id)
            .expect("process object");
        assert_eq!(process.icon, icon);
        assert!(!process.description.is_empty());
        assert!(process
            .requests
            .iter()
            .chain(&process.results)
            .all(|metric| !metric.description.is_empty()));
    }
    assert_eq!(
        app.engine
            .hierarchy()
            .live_objects()
            .filter(|object| matches!(
                app.engine.hierarchy().object(*object).kind,
                NodeKind::Department | NodeKind::Process
            ))
            .count(),
        4
    );
    assert_eq!(app.engine.hierarchy().object_metric_count(), 5);
    for id in [&mining, &packaging, &storage] {
        let object = app.engine.hierarchy().find_object(id).unwrap();
        assert_eq!(
            app.engine.hierarchy().object(object).kind,
            NodeKind::Process
        );
    }
    assert!(app.production.data.bindings.contains_key(&mining));
    assert!(app.production.data.bindings.contains_key(&packaging));
    assert!(app.production.data.bindings.contains_key(&storage));
    assert_eq!(
        fact(&app, &packaging, "Кристалл", Direction::Request),
        MetricValue::Number(0.0)
    );
    let (_, terminal) = app
        .engine
        .find_entry_in_direction(&storage, "Упакованный кристалл", Direction::Result)
        .unwrap();
    assert_eq!(
        app.engine.values().status[terminal.idx()],
        StatusCode::Surplus
    );
    let messages = app.sidebar.chats.get(&enterprise).expect("enterprise chat");
    assert!(messages.iter().any(|message| !message.widgets.is_empty()));
    let snapshot = WorkspaceSnapshot::capture(&app);
    assert!(snapshot.production.bindings.contains_key(&mining));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn storage_consumes_input_and_saves_only_boxed_png_by_stable_ids() {
    let (mut app, directory) = test_app("crystal_storage_real_file");
    let result = app.apply_template("crystal_production").unwrap();
    let (enterprise, _mining, packaging, storage) = crystal_ids(&result);
    let root = directory.join("chosen-output");
    app.set_enterprise_folder(&enterprise, root.clone())
        .unwrap();

    let packaging_result = root
        .join(&enterprise)
        .join(&packaging)
        .join("run-000042")
        .join("boxed.png");
    std::fs::create_dir_all(packaging_result.parent().unwrap()).unwrap();
    let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([40, 80, 160, 255]));
    image.save(&packaging_result).unwrap();
    app.production.data.artifacts.push(Artifact {
        run_id: "run-000042".to_owned(),
        stage: ArtifactStage::BoxedCrystal,
        producer_process: packaging.clone(),
        path: packaging_result.clone(),
        status: ArtifactStatus::Available,
    });
    app.adjust_result_fact(&packaging, "Упакованный кристалл", 1.0)
        .unwrap();
    app.sync_canvas_from_engine();

    let config = app.voice.image_config();
    assert!(app.start_process_run(&storage, &config));

    assert_eq!(
        fact(&app, &packaging, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(0.0)
    );
    assert_eq!(
        fact(&app, &storage, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(1.0)
    );
    let stored = root
        .join(&enterprise)
        .join(&storage)
        .join("run-000042")
        .join("boxed.png");
    assert!(stored.is_file());
    assert_eq!(&std::fs::read(&stored).unwrap()[..8], b"\x89PNG\r\n\x1a\n");
    assert!(
        !root
            .join(&enterprise)
            .join(&storage)
            .join("run-000042")
            .join("crystal.png")
            .exists()
    );
    assert!(
        packaging_result.is_file(),
        "доказательство Упаковки остаётся, хотя ресурс списан"
    );
    let messages = app.sidebar.chats.get(&storage).unwrap();
    assert!(messages.iter().any(|message| {
        message
            .widgets
            .iter()
            .any(|widget| matches!(widget, ChatWidget::File { .. }))
    }));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn pause_single_cycle_and_provider_choices_survive_snapshot() {
    let (mut app, directory) = test_app("crystal_pause_provider_snapshot");
    let result = app.apply_template("crystal_production").unwrap();
    let (enterprise, mining, packaging, storage) = crystal_ids(&result);
    app.control_production(&enterprise, ProductionControl::SingleCycle)
        .unwrap();
    for process in [&mining, &packaging, &storage] {
        assert!(app.production.data.single_cycle.contains(process));
    }
    app.voice.set_provider(
        ModelCapability::Video,
        crate::app::voice::ModelProvider::LiteLlm,
    );
    app.voice
        .select_model(ModelCapability::Video, "local/video-model".to_owned());
    app.voice
        .select_model(ModelCapability::Image, "custom-image-model".to_owned());
    app.sidebar.secret_inputs.insert(
        "secret:test:gemini".to_owned(),
        "never-persist-secret".to_owned(),
    );
    let snapshot = WorkspaceSnapshot::capture(&app);
    let json = serde_json::to_string(&snapshot).unwrap();
    assert!(json.contains("local/video-model"));
    assert!(json.contains("custom-image-model"));
    assert!(!json.contains("GEMINI_API_KEY"));
    assert!(!json.contains("LITELLM_API_KEY"));
    assert!(!json.contains("never-persist-secret"));
    drop(app);

    let (mut restored, restored_directory) = test_app("crystal_pause_provider_restored");
    restored.engine = polygram_core::Engine::new();
    crate::app::persistence::restore(&mut restored, snapshot).expect("restore production snapshot");
    assert!(
        !restored.canvas.objects.is_empty(),
        "restored map must contain template objects"
    );
    assert!(restored.production.data.paused.contains(&enterprise));
    assert!(restored.production.data.single_cycle.contains(&mining));
    assert_eq!(
        restored.voice.provider(ModelCapability::Video),
        crate::app::voice::ModelProvider::LiteLlm
    );
    assert_eq!(
        restored.voice.selected_model(ModelCapability::Video),
        "local/video-model"
    );
    assert_eq!(
        restored.voice.selected_model(ModelCapability::Image),
        "custom-image-model"
    );
    drop(restored);
    std::fs::remove_dir_all(directory).unwrap();
    std::fs::remove_dir_all(restored_directory).unwrap();
}

#[test]
fn asap_pipeline_pause_and_single_cycle_use_real_completion_paths() {
    let (mut app, directory) = test_app("crystal_asap_pipeline");
    let result = app.apply_template("crystal_production").unwrap();
    let (enterprise, mining, packaging, storage) = crystal_ids(&result);
    let root = directory.join("pipeline-output");
    app.set_enterprise_folder(&enterprise, root.clone())
        .unwrap();
    app.production.media_stub = true;
    app.control_production(&enterprise, ProductionControl::PauseToggle)
        .unwrap();

    app.tick_production();
    assert_eq!(
        fact(&app, &mining, "Кристалл", Direction::Result),
        MetricValue::Number(0.0)
    );
    assert_eq!(
        fact(&app, &packaging, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(0.0)
    );
    assert_eq!(
        fact(&app, &storage, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(1.0)
    );
    assert!(
        root.join(&enterprise)
            .join(&storage)
            .join("run-000001")
            .join("boxed.png")
            .is_file()
    );
    app.tick_production();
    assert_eq!(
        fact(&app, &storage, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(2.0)
    );

    app.control_production(&enterprise, ProductionControl::PauseToggle)
        .unwrap();
    let paused_stock = fact(&app, &mining, "Кристалл", Direction::Result);
    app.tick_production();
    assert_eq!(
        fact(&app, &mining, "Кристалл", Direction::Result),
        paused_stock
    );

    app.control_production(&enterprise, ProductionControl::SingleCycle)
        .unwrap();
    app.tick_production();
    assert_eq!(
        fact(&app, &storage, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(3.0)
    );
    assert!(app.production.data.single_cycle.is_empty());
    let finished_stock = fact(&app, &storage, "Упакованный кристалл", Direction::Result);
    app.tick_production();
    assert_eq!(
        fact(&app, &storage, "Упакованный кристалл", Direction::Result),
        finished_stock
    );
    let status = app.execution_status(Some(&enterprise));
    assert_eq!(status["has_confirmed_result"], true);
    assert!(status["stored_results"].as_array().unwrap().len() >= 2);
    assert!(
        status["stored_results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|result| { std::path::Path::new(result["path"].as_str().unwrap()).is_file() })
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn failed_step_consumes_resource_and_manual_retry_uses_next_one() {
    let (mut app, directory) = test_app("crystal_failed_step");
    let result = app.apply_template("crystal_production").unwrap();
    let (enterprise, mining, packaging, storage) = crystal_ids(&result);
    app.set_enterprise_folder(&enterprise, directory.join("failure-output"))
        .unwrap();
    app.production.media_stub = true;
    app.control_production(&enterprise, ProductionControl::PauseToggle)
        .unwrap();
    app.tick_production();
    app.production.media_stub_failure = Some(packaging.clone());
    app.tick_production();
    assert!(app.production.data.blocked.contains(&packaging));
    let status = app.execution_status(Some(&packaging));
    assert_eq!(status["processes"][0]["state"], "error");
    assert!(
        status["processes"][0]["last_error"]
            .as_str()
            .unwrap()
            .contains("Тестовый сбой")
    );
    assert_eq!(status["has_confirmed_result"], false);
    assert!(
        app.sidebar.chats["agent-poly"]
            .iter()
            .any(|message| message.text.contains("Успешный результат не подтверждён"))
    );
    assert_eq!(
        fact(&app, &packaging, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(0.0)
    );
    let failed = app
        .production
        .data
        .artifacts
        .iter()
        .find(|artifact| artifact.run_id == "run-000002")
        .unwrap();
    assert_eq!(failed.status, ArtifactStatus::Failed);
    app.tick_production();
    assert!(app.production.data.blocked.contains(&packaging));
    assert_eq!(
        fact(&app, &packaging, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(0.0)
    );

    app.production.media_stub_failure = None;
    app.control_production(&packaging, ProductionControl::Retry)
        .unwrap();
    app.tick_production();
    assert_eq!(
        fact(&app, &packaging, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(0.0)
    );
    assert_eq!(
        fact(&app, &storage, "Упакованный кристалл", Direction::Result),
        MetricValue::Number(2.0)
    );
    let consumed = app
        .production
        .data
        .artifacts
        .iter()
        .find(|artifact| artifact.run_id == "run-000003" && artifact.producer_process == mining)
        .unwrap();
    assert_eq!(consumed.status, ArtifactStatus::Consumed);
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn restored_active_run_fails_explicitly_without_duplicate_generation() {
    let (mut app, directory) = test_app("crystal_active_run_snapshot");
    let result = app.apply_template("crystal_production").unwrap();
    let (enterprise, mining, packaging, _storage) = crystal_ids(&result);
    let root = directory.join("restart-output");
    app.set_enterprise_folder(&enterprise, root.clone())
        .unwrap();
    let raw_path = root.join("raw.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
        .save(&raw_path)
        .unwrap();
    app.production.data.artifacts.push(Artifact {
        run_id: "run-000001".to_owned(),
        stage: ArtifactStage::RawCrystal,
        producer_process: mining.clone(),
        path: raw_path,
        status: ArtifactStatus::Consumed,
    });
    let result_path = directory.join("missing-result.json");
    app.production.workers.insert(
        packaging.clone(),
        ActiveRun {
            record: ActiveRunRecord {
                run_id: "run-000001".to_owned(),
                process_id: packaging.clone(),
                operation: "package".to_owned(),
                output_path: root.join("boxed.png"),
                request_path: directory.join("request.json"),
                result_path: result_path.clone(),
                input_run_id: Some("run-000001".to_owned()),
            },
            child: None,
            started: Instant::now(),
        },
    );
    app.voice
        .select_model(ModelCapability::Image, String::new());
    let snapshot = WorkspaceSnapshot::capture(&app);
    assert_eq!(snapshot.production.active_runs.len(), 1);
    drop(app);

    let (mut restored, restored_directory) = test_app("crystal_active_run_restored");
    restored.engine = polygram_core::Engine::new();
    crate::app::persistence::restore(&mut restored, snapshot).unwrap();
    assert!(restored.production.workers.contains_key(&packaging));
    restored.tick_production();
    assert!(restored.production.data.blocked.contains(&packaging));
    assert!(!restored.production.workers.contains_key(&packaging));
    let messages = restored.sidebar.chats.get(&packaging).unwrap();
    assert!(
        messages
            .iter()
            .any(|message| message.text.contains("перезапущен"))
    );
    drop(restored);
    std::fs::remove_dir_all(directory).unwrap();
    std::fs::remove_dir_all(restored_directory).unwrap();
}

#[test]
fn invalid_generated_image_never_becomes_result_file() {
    let directory =
        std::env::temp_dir().join(format!("polygram_invalid_png_{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("result.download");
    let destination = directory.join("result.png");
    std::fs::write(&source, b"not an image").unwrap();
    assert!(validate_png(&source, &destination).is_err());
    assert!(!destination.exists());
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn every_production_step_is_a_session_linked_to_its_producer() {
    use crate::app::sidebar::sessions::{SessionInitiator, SessionStatus};

    let (mut app, directory) = test_app("crystal_sessions");
    let result = app.apply_template("crystal_production").unwrap();
    let (enterprise, mining, packaging, _storage) = crystal_ids(&result);
    app.set_enterprise_folder(&enterprise, directory.join("sessions-output"))
        .unwrap();
    app.production.media_stub = true;
    app.control_production(&enterprise, ProductionControl::PauseToggle)
        .unwrap();
    app.tick_production();
    app.production.media_stub_failure = Some(packaging.clone());
    app.tick_production();

    let cycles = |app: &PolygramApp, id: &str| {
        app.sidebar
            .chat_sessions(id)
            .iter()
            .filter(|session| session.initiator == SessionInitiator::Production)
            .cloned()
            .collect::<Vec<_>>()
    };
    let mined = cycles(&app, &mining);
    assert!(mined.len() >= 2, "каждый цикл Добычи — своя сессия");
    assert!(mined
        .iter()
        .all(|session| session.status == SessionStatus::Done));
    assert!(mined[0].archived && !mined.last().unwrap().archived);

    let packed = cycles(&app, &packaging);
    let failed = packed.last().unwrap();
    assert_eq!(failed.status, SessionStatus::Error);
    assert!(!failed.archived);
    let source = failed.source.as_ref().expect("ссылка на цикл Добычи");
    assert_eq!(source.target_id, mining);
    assert!(mined.iter().any(|session| session.id == source.session_id));
    assert!(app.sidebar.running_production_session(&packaging).is_none());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

use super::binding_picker::binding_candidates;
use super::complete_pending_binding::complete_pending_binding;
use super::{render, SCREEN_MARGIN};
use crate::app::id::unique_id;
use crate::app::persistence::{self, set_path_for_tests};
use crate::app::sources::binding_targets::awaiting_targets;
use crate::app::sources::model::{FetchedMetric, MetricBinding, SourceConfig};
use crate::app::sources::{SourceDeleteConfirmation, SourcesState};
use crate::app::PolygramApp;
use polygram_canvas::register_inter_fonts;
use polygram_core::{Command, Direction, Engine, MetricKind, MetricValue, NodeKind, Scope};

fn add_process_with_views(app: &mut PolygramApp) {
    app.engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddObject {
                    id: Some("process".into()),
                    name: "Процесс ".repeat(80),
                    kind: NodeKind::Process,
                    author: None,
                    at: None,
                    parent: None,
                    direction: None,
                    icon: None,
                    description: None,
                },
                Command::AddMetricDef {
                    id: Some("views_def".into()),
                    name: "Просмотры".into(),
                    kind: MetricKind::Number,
                    unit: String::new(),
                    api: None,
                },
                Command::AddMetricEntry {
                    object: "process".into(),
                    dir: Direction::Result,
                    id: Some("views".into()),
                    metric_def: "views_def".into(),
                    name: "Просмотры".into(),
                    value: MetricValue::Null,
                    required: MetricValue::Null,
                    max: None,
                    fact: MetricValue::Null,
                },
            ],
        )
        .expect("create binding target");
}

#[test]
fn reference_windows_render_together_without_panics() {
    let directory =
        std::env::temp_dir().join(format!("polygram_sources_ui_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("create UI test directory");
    let mut app = PolygramApp::new();
    set_path_for_tests(&mut app, directory.join("workspace.json"));
    app.engine = Engine::new();
    app.sources = SourcesState::new();
    add_process_with_views(&mut app);
    let mut source = SourceConfig::new();
    source.name = "Проверка API".to_owned();
    source.apply_fetch(
        &[FetchedMetric {
            path: "$.subscribers".to_owned(),
            name: "Подписчики".to_owned(),
            value: serde_json::json!(42),
        }],
        true,
        chrono::Utc::now(),
    );
    let source_id = source.id.clone();
    app.sources.registry_mut().add_source(source);
    app.sources.ui.view.open = true;
    app.sources.ui.view.selected_source = Some(source_id.clone());
    app.sources.ui.view.window_position = Some([40.0, 500.0]);
    app.sources.ui.view.window_size = Some([900.0, 120.0]);
    app.sources.ui.confirm_delete = Some(SourceDeleteConfirmation {
        source_ids: vec![source_id],
        permanent: false,
    });
    app.sources.add_source();
    let context = egui::Context::default();
    register_inter_fonts(&context);
    app.canvas.theme.apply_egui_style(&context);
    let published = app.published();
    let mut output = context.run_pass(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            ..egui::RawInput::default()
        },
        |context| {
            render(&mut app, context, &published);
        },
    );
    output.textures_delta.clear();
    let sources_rect = context
        .memory(|memory| memory.area_rect(egui::Id::new("sources_window")))
        .expect("sources window rectangle");
    assert!((sources_rect.top() - SCREEN_MARGIN).abs() < 0.01);
    assert!((sources_rect.bottom() - (900.0 - SCREEN_MARGIN)).abs() < 0.01);
    assert!(
        sources_rect.width() <= 900.0,
        "window width was {}",
        sources_rect.width()
    );
    assert!(sources_rect.width() >= 680.0);
    assert!(sources_rect.right() <= 1440.0 - SCREEN_MARGIN);
    assert!(app.sources.ui.view.open);
    assert!(app.sources.ui.editor.is_some());
    assert!(app.sources.ui.confirm_delete.is_some());

    let mut output = context.run_pass(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            ..egui::RawInput::default()
        },
        |context| {
            render(&mut app, context, &published);
        },
    );
    output.textures_delta.clear();
    let stable_rect = context
        .memory(|memory| memory.area_rect(egui::Id::new("sources_window")))
        .expect("stable sources window rectangle");
    assert!(
        (stable_rect.width() - sources_rect.width()).abs() < 1.0,
        "window width changed from {} to {}",
        sources_rect.width(),
        stable_rect.width()
    );
    assert!(stable_rect.right() <= 1440.0 - SCREEN_MARGIN);

    app.sources.open_for_binding(MetricBinding {
        object: "process".into(),
        entry: "views".into(),
    });
    let published = app.published();
    let mut output = context.run_pass(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            ..egui::RawInput::default()
        },
        |context| {
            render(&mut app, context, &published);
        },
    );
    output.textures_delta.clear();
    assert!(app.sources.ui.pending_binding.is_some());
    let binding_window_rect = context
        .memory(|memory| memory.area_rect(egui::Id::new("sources_window")))
        .expect("binding sources window rectangle");
    assert!(binding_window_rect.width() <= 900.0);
    assert!(binding_window_rect.right() <= 1440.0 - SCREEN_MARGIN);
    let mut previous_width = binding_window_rect.width();
    for _ in 0..3 {
        let mut output = context.run_pass(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 900.0),
                )),
                ..egui::RawInput::default()
            },
            |context| {
                render(&mut app, context, &published);
            },
        );
        output.textures_delta.clear();
        let rect = context
            .memory(|memory| memory.area_rect(egui::Id::new("sources_window")))
            .expect("stable binding sources window rectangle");
        assert!(
            (rect.width() - previous_width).abs() < 1.0,
            "binding window width changed from {previous_width} to {}",
            rect.width()
        );
        assert!(rect.right() <= 1440.0 - SCREEN_MARGIN);
        previous_width = rect.width();
    }
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove UI test directory");
}

#[test]
fn binding_candidates_cover_all_active_sources_and_filter_search() {
    let make_source = |name: &str, metric_name: &str| {
        let mut source = SourceConfig::new();
        source.name = name.into();
        source.apply_fetch(
            &[FetchedMetric {
                path: format!("$.{metric_name}"),
                name: metric_name.into(),
                value: serde_json::json!(1),
            }],
            true,
            chrono::Utc::now(),
        );
        source
    };
    let youtube = make_source("YouTube", "views");
    let youtube_id = youtube.id.clone();
    let bank = make_source("Monobank", "balance");
    let bank_id = bank.id.clone();
    let mut deleted = make_source("Old API", "hidden");
    deleted.deleted = true;
    deleted.enabled = false;
    let sources = vec![youtube, bank, deleted];

    let all = binding_candidates(&sources, "");
    assert_eq!(all.len(), 2);
    assert!(all.iter().any(|(source, _)| source.id == youtube_id));
    assert!(all.iter().any(|(source, _)| source.id == bank_id));
    assert_eq!(binding_candidates(&sources, "balance").len(), 1);
    assert_eq!(binding_candidates(&sources, "youtube").len(), 1);
    assert_eq!(binding_candidates(&sources, "$.views").len(), 1);
    assert!(binding_candidates(&sources, "hidden").is_empty());
}

#[test]
fn pending_binding_applies_cached_value_and_survives_restore() {
    let directory = std::env::temp_dir().join(unique_id("polygram_pending_binding"));
    std::fs::create_dir_all(&directory).expect("create binding test directory");
    let workspace_path = directory.join("workspace.json");
    let mut app = PolygramApp::new();
    set_path_for_tests(&mut app, workspace_path.clone());
    app.engine = Engine::new();
    app.sources = SourcesState::new();
    add_process_with_views(&mut app);
    let mut source = SourceConfig::new();
    source.apply_fetch(
        &[FetchedMetric {
            path: "$.views".into(),
            name: "views".into(),
            value: serde_json::json!(42),
        }],
        true,
        chrono::Utc::now(),
    );
    let source_id = source.id.clone();
    let metric_id = source.metrics[0].id.clone();
    app.sources.registry_mut().add_source(source);
    app.sources.open_for_binding(MetricBinding {
        object: "process".into(),
        entry: "views".into(),
    });
    app.sources.ui.binding_search = "views".into();

    complete_pending_binding(&mut app, &source_id, &metric_id);
    app.tick_sources();

    assert!(app.sources.ui.pending_binding.is_none());
    assert!(app.sources.ui.binding_search.is_empty());
    let (_, entry_ix) = app.engine.find_entry("process", "views").expect("entry");
    assert_eq!(
        app.engine.values().value[entry_ix.idx()],
        MetricValue::Number(42.0)
    );
    assert!(
        awaiting_targets(&app.engine, &app.engine.geometry(), app.sources.registry()).is_empty()
    );
    persistence::save_now_result(&mut app).expect("save bound workspace");
    let snapshot: persistence::WorkspaceSnapshot =
        serde_json::from_slice(&std::fs::read(&workspace_path).expect("read bound workspace"))
            .expect("decode bound workspace");

    let mut restored = PolygramApp::new();
    set_path_for_tests(&mut restored, workspace_path);
    restored.engine = Engine::new();
    restored.sources = SourcesState::new();
    persistence::restore(&mut restored, snapshot).expect("restore bound workspace");
    let (_, restored_ix) = restored
        .engine
        .find_entry("process", "views")
        .expect("restored entry");
    assert_eq!(
        restored.engine.values().value[restored_ix.idx()],
        MetricValue::Number(42.0)
    );
    assert!(awaiting_targets(
        &restored.engine,
        &restored.engine.geometry(),
        restored.sources.registry()
    )
    .is_empty());

    drop(app);
    drop(restored);
    std::fs::remove_dir_all(directory).expect("remove binding test directory");
}

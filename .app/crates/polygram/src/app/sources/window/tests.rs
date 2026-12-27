use super::*;
use crate::app::persistence::set_path_for_tests;
use crate::app::sources::catalog::{metric, Service};
use crate::app::sources::editor::SourceDraft;
use crate::app::sources::model::{FetchOutcome, FetchPurpose, MetricBinding};
use crate::app::sources::SourcesState;
use polygram_core::{Command, Engine, MetricValue, NodeKind, Scope};

fn app(name: &str) -> PolygramApp {
    let folder = std::env::temp_dir().join(crate::app::id::unique_id(name));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = PolygramApp::new();
    set_path_for_tests(&mut app, folder.join("workspace.json"));
    app.engine = Engine::new();
    app.sources = SourcesState::new();
    app.engine
        .apply(
            Scope::Root,
            Command::AddObject {
                id: Some("p".into()),
                name: "YouTube".into(),
                kind: NodeKind::Process,
                author: None,
                at: None,
                parent: None,
                direction: None,
                icon: None,
                description: None,
            },
        )
        .unwrap();
    app.sync_canvas_from_engine();
    app
}

/// Подключённый YouTube без сети: ответ сервиса подставлен.
fn connected(app: &mut PolygramApp) -> String {
    let mut draft = SourceDraft::new(Service::YouTube.config());
    let id = draft.config.id.clone();
    draft.config.auth_secret_ref = "source:test".into();
    draft.apply_test_outcome(FetchOutcome::Success {
        source_id: id.clone(),
        purpose: FetchPurpose::Test,
        metrics: vec![metric("$.views".into(), "Просмотры", "", 980.0), metric("$.subs".into(), "Подписчики", "", 1118.0)],
    });
    app.sources.ui.window = Some(Step::Connect);
    app.sources.ui.editor = Some(draft);
    connect::advance(app);
    assert_eq!(app.sources.ui.window, Some(Step::Values(id.clone())));
    id
}

fn value(app: &PolygramApp, entry: &str) -> MetricValue {
    let (_, ix) = app.engine.find_entry("p", entry).unwrap();
    app.engine.values().value[ix.idx()].clone()
}

#[test]
fn chosen_value_appears_on_the_map() {
    let mut app = app("polygram_source_shown");
    let id = connected(&mut app);
    let source = app.sources.registry().get(&id).unwrap().clone();
    assert!(app.show_on_map(&id, &source.metrics[0]).unwrap_err().contains("выберите процесс"));
    app.sources.ui.process = Some("p".into());
    app.show_on_map(&id, &source.metrics[0]).unwrap();
    app.tick_sources();
    assert_eq!(value(&app, "Просмотры"), MetricValue::Number(980.0));

    // Другое значение для того же показателя заменяет прежнее, а не спорит с ним.
    let binding = MetricBinding { object: "p".into(), entry: "Просмотры".into() };
    app.sources.unbind(&binding);
    app.sources.add_binding(&id, &source.metrics[1].id, binding);
    let bound: Vec<_> = app.sources.registry().get(&id).unwrap().metrics.iter().map(|metric| metric.bindings.len()).collect();
    assert_eq!(bound, [0, 1]);
}

#[test]
fn key_inside_a_link_is_taken_out() {
    let (url, name, key) = crate::app::sources::model::split_url_secret("https://shop.test/api?day=1&token=abc").unwrap();
    assert_eq!((url.as_str(), name.as_str(), key.as_str()), ("https://shop.test/api?day=1", "token", "abc"));
    assert_eq!(crate::app::sources::model::split_url_secret("https://shop.test/api?day=1"), None);
}

#[test]
fn service_that_needs_a_key_asks_for_it() {
    let mut draft = SourceDraft::new(Service::Other.config());
    let id = draft.config.id.clone();
    draft.apply_test_outcome(FetchOutcome::Failure { source_id: id, purpose: FetchPurpose::Test, error: "источник вернул HTTP 401".into() });
    assert_eq!(draft.config.auth_mode, crate::app::sources::model::AuthMode::Bearer);
    assert!(draft.error.unwrap().contains("просит ключ"));
    assert!(!draft.tested);
}

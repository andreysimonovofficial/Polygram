use super::*;
use crate::app::persistence::set_path_for_tests;
use crate::app::sources::catalog::{metric, Service};
use crate::app::sources::editor::SourceDraft;
use crate::app::sources::model::{FetchOutcome, FetchPurpose, MetricBinding};
use crate::app::sources::SourcesState;
use polygram_core::{Command, Direction, Engine, MetricKind, MetricValue, NodeKind, Scope};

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
        metrics: vec![
            metric("$.views".into(), "Просмотры", "", 980.0),
            metric("$.subs".into(), "Подписчики", "", 1118.0),
        ],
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
    assert!(app
        .show_on_map(&id, &source.metrics[0])
        .unwrap_err()
        .contains("выберите процесс"));
    app.sources.ui.process = Some("p".into());
    app.show_on_map(&id, &source.metrics[0]).unwrap();
    app.tick_sources();
    assert_eq!(value(&app, "Просмотры"), MetricValue::Number(980.0));

    // Другое значение для того же показателя заменяет прежнее, а не спорит с ним.
    let binding = MetricBinding {
        object: "p".into(),
        entry: "Просмотры".into(),
    };
    app.sources.unbind(&binding);
    app.sources.add_binding(&id, &source.metrics[1].id, binding);
    let bound: Vec<_> = app
        .sources
        .registry()
        .get(&id)
        .unwrap()
        .metrics
        .iter()
        .map(|metric| metric.bindings.len())
        .collect();
    assert_eq!(bound, [0, 1]);
}

#[test]
fn a_request_takes_what_is_already_there_from_a_service() {
    use crate::app::interaction::metric::{Draft, MetricDialog};
    let mut app = app("polygram_source_request");
    let id = connected(&mut app);
    let mut draft = Draft::of(
        MetricKind::Number,
        &MetricValue::Number(1200.0),
        String::new(),
    );
    draft.name = "Нужно подписчиков".into();
    let mut dialog = MetricDialog {
        object_id: "p".into(),
        direction: Direction::Request,
        entry_id: None,
        draft,
        error: None,
    };
    let entry = app.save_metric(&dialog).unwrap();
    let state = |app: &PolygramApp| {
        let (_, ix) = app.engine.find_entry("p", &entry).unwrap();
        let values = app.engine.values();
        (
            values.value[ix.idx()].clone(),
            values.required[ix.idx()].clone(),
            values.status[ix.idx()] == polygram_core::StatusCode::Ok,
        )
    };
    let binding = MetricBinding {
        object: "p".into(),
        entry: entry.clone(),
    };
    let subs = app.sources.registry().get(&id).unwrap().metrics[1]
        .id
        .clone();
    app.sources.add_binding(&id, &subs, binding);
    app.tick_sources();
    // Сервис присылает, сколько есть. Сколько нужно, остаётся за человеком.
    assert_eq!(
        state(&app),
        (
            MetricValue::Number(1118.0),
            MetricValue::Number(1200.0),
            false
        )
    );
    let journal = app.engine.command_journal().to_vec();
    let (again, _) = polygram_core::Engine::from_command_journal(journal)
        .map(|engine| (engine, ()))
        .unwrap();
    let (_, ix) = again.find_entry("p", &entry).unwrap();
    assert_eq!(
        again.values().value[ix.idx()],
        MetricValue::Number(1118.0),
        "после перезапуска число на месте"
    );

    dialog.entry_id = Some(entry.clone());
    dialog.draft = Draft::of(
        MetricKind::Number,
        &MetricValue::Number(1000.0),
        String::new(),
    );
    dialog.draft.name = "Нужно подписчиков".into();
    app.save_metric(&dialog).unwrap();
    assert!(state(&app).2, "набралось нужное");
    // Человек вернул связь на карте: числа сервиса здесь больше нет.
    dialog.draft.leaves_service = true;
    app.save_metric(&dialog).unwrap();
    app.tick_sources();
    assert_eq!(
        state(&app),
        (MetricValue::Number(0.0), MetricValue::Number(1000.0), false)
    );
    assert!(app
        .sources
        .registry()
        .get(&id)
        .unwrap()
        .metrics
        .iter()
        .all(|metric| metric.bindings.is_empty()));
}

#[test]
fn key_inside_a_link_is_taken_out() {
    let (url, name, key) =
        crate::app::sources::model::split_url_secret("https://shop.test/api?day=1&token=abc")
            .unwrap();
    assert_eq!(
        (url.as_str(), name.as_str(), key.as_str()),
        ("https://shop.test/api?day=1", "token", "abc")
    );
    assert_eq!(
        crate::app::sources::model::split_url_secret("https://shop.test/api?day=1"),
        None
    );
}

#[test]
fn service_that_needs_a_key_asks_for_it() {
    let mut draft = SourceDraft::new(Service::Other.config());
    let id = draft.config.id.clone();
    draft.apply_test_outcome(FetchOutcome::Failure {
        source_id: id,
        purpose: FetchPurpose::Test,
        error: "источник вернул HTTP 401".into(),
    });
    assert_eq!(
        draft.config.auth_mode,
        crate::app::sources::model::AuthMode::Bearer
    );
    assert!(draft.error.unwrap().contains("просит ключ"));
    assert!(!draft.tested);
}

#[test]
fn silent_source_turns_its_value_gray_and_an_answer_brings_it_back() {
    let now = chrono::Utc::now();
    let mut source = crate::app::sources::catalog::Service::YouTube.config();
    assert!(
        !source.stale(now),
        "ещё ни разу не обновлялось: показывать нечего"
    );
    source.last_sync = Some(now - chrono::Duration::minutes(90));
    assert!(!source.stale(now), "один пропуск — не сбой");
    source.last_sync = Some(now - chrono::Duration::hours(3));
    assert!(source.stale(now));
    source.refresh_mode = crate::app::sources::model::RefreshMode::Manual;
    assert!(!source.stale(now), "вручную обновляют, когда хотят");
    source.last_error = Some("HTTP 401".to_owned());
    assert!(source.stale(now));
}

#[test]
fn ready_key_is_offered_only_to_its_own_service() {
    use crate::app::sources::catalog::Service;
    let mut registry = crate::app::sources::model::SourceRegistry::default();
    registry.name_key("a", Service::Buffer);
    registry.name_key("b", Service::Buffer);
    registry.name_key("a", Service::Buffer);
    assert_eq!(
        registry
            .keys()
            .iter()
            .map(|key| key.name.as_str())
            .collect::<Vec<_>>(),
        ["Ключ Buffer", "Ключ Buffer 2"]
    );
    assert!(
        Service::Buffer.shares_key(Service::LinkedIn)
            && !Service::Buffer.shares_key(Service::YouTube)
    );
}

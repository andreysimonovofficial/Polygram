use polygram_core::{
    types::local_clock, Command, Direction, Every, MetricKind, MetricValue, NodeKind, Repeat,
};

use super::*;
use crate::app::{
    sidebar::{sessions::SessionStatus, state::NodeEntityKind},
    test_support::test_app,
};

fn metric(
    object: &str,
    dir: Direction,
    id: &str,
    kind: MetricKind,
    value: MetricValue,
) -> [Command; 2] {
    let (fact, required) = if dir == Direction::Request {
        (MetricValue::Null, value)
    } else {
        (value, MetricValue::Null)
    };
    [
        Command::AddMetricDef {
            id: Some(id.to_owned()),
            name: id.to_owned(),
            kind,
            unit: "шт.".to_owned(),
            api: None,
        },
        Command::AddMetricEntry {
            object: object.to_owned(),
            dir,
            id: Some(id.to_owned()),
            metric_def: id.to_owned(),
            name: id.to_owned(),
            value: fact,
            required,
            max: None,
            fact: MetricValue::Null,
        },
    ]
}

/// Отдел 1 с процессами 205 → 206: тексты передаются по показателю «Тексты».
fn factory(name: &str) -> (PolygramApp, std::path::PathBuf) {
    let (mut app, directory) = test_app(name);
    for (id, kind, parent) in [
        ("1", NodeKind::Department, None),
        ("205", NodeKind::Process, Some("1")),
        ("206", NodeKind::Process, Some("1")),
    ] {
        app.apply_cmd(Command::AddObject {
            id: Some(id.to_owned()),
            name: format!("Узел {id}"),
            kind,
            author: None,
            at: None,
            parent: parent.map(str::to_owned),
            direction: None,
            icon: None,
            description: None,
        });
    }
    app.sidebar.node_configs.clear();
    // Работа Claude Code только встаёт в очередь: настоящая модель в проверках не вызывается.
    for id in ["205", "206"] {
        let mut config = app.sidebar.node_config(id);
        config.claude.enabled = true;
        app.sidebar.set_node_config(id, config);
    }
    let mut commands: Vec<Command> = metric(
        "205",
        Direction::Result,
        "Тексты",
        MetricKind::Number,
        MetricValue::Number(0.0),
    )
    .into();
    commands.extend(
        metric(
            "206",
            Direction::Request,
            "Тексты",
            MetricKind::Number,
            MetricValue::Number(1.0),
        )
        .into_iter()
        .skip(1),
    );
    commands.extend(metric(
        "206",
        Direction::Result,
        "Посты",
        MetricKind::Number,
        MetricValue::Null,
    ));
    commands.push(Command::Connect {
        from_object: "205".to_owned(),
        from_entry: "Тексты".to_owned(),
        to_object: "206".to_owned(),
        to_entry: "Тексты".to_owned(),
        throughput: 100.0,
    });
    app.apply_batch(commands);
    app.look_at_requests();
    (app, directory)
}

fn texts(app: &mut PolygramApp, count: f64) {
    app.apply_cmd(Command::SetValue {
        object: "205".to_owned(),
        entry: "Тексты".to_owned(),
        value: MetricValue::Number(count),
    });
    app.look_at_requests();
}

fn starts(app: &PolygramApp, id: &str) -> usize {
    let messages = app.sidebar.chats.get(id).map_or(&[][..], Vec::as_slice);
    messages
        .iter()
        .filter(|message| message.source_id.as_deref() == Some("request"))
        .count()
}

fn finish(app: &mut PolygramApp, id: &str, status: SessionStatus) {
    let session = app.sidebar.last_start(id).unwrap().id.clone();
    if let Some(session) = app
        .sidebar
        .sessions
        .get_mut(id)
        .and_then(|list| list.iter_mut().find(|item| item.id == session))
    {
        session.open_cycles.clear();
    }
    app.sidebar.complete_session(
        id,
        &session,
        "Готово".to_owned(),
        crate::app::id::unique_id("done"),
        Vec::new(),
        status,
    );
}

#[test]
fn a_process_starts_itself_when_its_request_is_met() {
    let (mut app, directory) = factory("runs_start");
    assert_eq!(starts(&app, "206"), 0);
    assert!(
        app.run_line("206")
            .unwrap()
            .text
            .contains("есть 0 из 1 шт."),
        "{:?}",
        app.run_line("206")
    );

    app.sidebar.append_message_once(
        "205",
        crate::app::sidebar::state::MessageRole::Agent,
        "Текст о карте".to_owned(),
        "a1".to_owned(),
    );
    texts(&mut app, 1.0);
    app.look_at_requests();
    assert_eq!(starts(&app, "206"), 1, "один раз, а не при каждом взгляде");
    let task = app.sidebar.chats["206"]
        .iter()
        .find(|message| message.source_id.is_some())
        .unwrap();
    assert!(
        task.text.contains("Тексты: 1 шт.") && task.text.contains("Текст о карте"),
        "{}",
        task.text
    );
    let session = app.sidebar.last_start("206").unwrap();
    assert_eq!(session.source.as_ref().unwrap().target_id, "205");

    assert_eq!(app.run_line("206").unwrap().state, RunState::Working);
    assert_eq!(
        app.execution_status(Some("1"))["processes"][1]["state"],
        "running"
    );

    texts(&mut app, 2.0);
    assert_eq!(starts(&app, "206"), 1, "вторая работа ждёт первую");
    finish(&mut app, "206", SessionStatus::Error);
    assert_eq!(app.run_line("206").unwrap().state, RunState::Failed);
    app.look_at_requests();
    assert_eq!(
        starts(&app, "206"),
        2,
        "новый результат прошлого шага — новая работа"
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_process_without_a_result_waits_for_the_person_to_set_it() {
    let (mut app, directory) = factory("runs_no_result");
    app.apply_cmd(Command::RemoveMetricEntry {
        object: "206".to_owned(),
        entry: "Посты".to_owned(),
    });
    texts(&mut app, 1.0);
    assert_eq!(starts(&app, "206"), 0);
    assert!(app
        .control_run("206", RunControl::Start)
        .unwrap_err()
        .contains("нет показателя"));
    assert_eq!(app.run_line("206").unwrap().state, RunState::NoResult);
    app.apply_batch(
        metric(
            "206",
            Direction::Result,
            "Посты 2",
            MetricKind::Number,
            MetricValue::Null,
        )
        .into(),
    );
    app.look_at_requests();
    assert_eq!(starts(&app, "206"), 1, "готовый Запрос не потерян");
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_pause_of_the_department_keeps_the_work_for_later() {
    let (mut app, directory) = factory("runs_pause");
    app.control_run("1", RunControl::Pause).unwrap();
    texts(&mut app, 1.0);
    assert_eq!(starts(&app, "206"), 0);
    assert_eq!(app.run_line("206").unwrap().state, RunState::PausedAbove);
    assert!(app.control_run("206", RunControl::PauseToggle).is_err());
    app.control_run("206", RunControl::Start).unwrap();
    assert_eq!(starts(&app, "206"), 1, "рукой можно начать и на паузе");
    assert!(app.control_run("206", RunControl::Start).is_err());
    finish(&mut app, "206", SessionStatus::Error);
    texts(&mut app, 2.0);
    app.control_run("1", RunControl::Resume).unwrap();
    app.look_at_requests();
    assert_eq!(starts(&app, "206"), 2);
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn people_and_old_maps_do_not_start_by_surprise() {
    let (mut app, directory) = factory("runs_people");
    let mut config = app.sidebar.node_config("206");
    config.entity = NodeEntityKind::Me;
    app.sidebar.set_node_config("206", config.clone());
    texts(&mut app, 1.0);
    config.entity = NodeEntityKind::Agent;
    app.sidebar.set_node_config("206", config);
    app.look_at_requests();
    assert_eq!(
        starts(&app, "206"),
        0,
        "смена исполнителя работу не начинает"
    );

    let old: RunsSnapshot = serde_json::from_str(
        r#"{"bindings":{"206":{"kind":"crystal_mining"}},"output_roots":{"1":"C:\\Кристаллы"},"paused":["1"],
            "artifacts":[{"stage":"raw_crystal"}],"active_runs":[],"next_run":7,"blocked":["206"]}"#,
    )
    .unwrap();
    let folders = app.runs.restore(old);
    assert_eq!(folders["1"], "C:\\Кристаллы");
    assert!(app.is_object_paused("206"));
    app.control_run("1", RunControl::Resume).unwrap();
    app.look_at_requests();
    assert_eq!(
        starts(&app, "206"),
        0,
        "готовый Запрос старой карты только запоминается"
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_repeat_starts_on_time_and_moves_to_the_next_time() {
    let (mut app, directory) = factory("runs_repeat");
    let now = local_clock(chrono::Utc::now());
    let repeat = Repeat::after(Every::Minutes(60), 0, now);
    app.apply_batch(
        metric(
            "205",
            Direction::Request,
            "Запуск",
            MetricKind::Repeat,
            MetricValue::Repeat(repeat),
        )
        .into(),
    );
    app.look_at_requests();
    assert_eq!(starts(&app, "205"), 0);
    // Время наступило, пока Polygram был закрыт: пропущенные часы дают один запуск.
    let missed = Repeat {
        next: now - chrono::Duration::hours(3),
        ..repeat
    };
    app.apply_cmd(Command::SetRequired {
        object: "205".to_owned(),
        entry: "Запуск".to_owned(),
        required: MetricValue::Repeat(missed),
    });
    app.look_at_requests();
    app.look_at_requests();
    assert_eq!(starts(&app, "205"), 1);
    let (_, entry) = app.engine.find_entry("205", "Запуск").unwrap();
    let MetricValue::Repeat(next) = app.engine.values().required[entry.idx()].clone() else {
        panic!("повтор остался повтором")
    };
    assert!(next.next > now);
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn processes_that_wake_each_other_are_stopped() {
    let (mut app, directory) = factory("runs_loop");
    for count in 1..=30 {
        texts(&mut app, f64::from(count));
        if app.sidebar.running_start("206").is_some() {
            finish(&mut app, "206", SessionStatus::Done);
        }
    }
    app.look_at_requests();
    assert_eq!(starts(&app, "206"), 20);
    assert!(app.is_object_paused("206"));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

/// Отдел 1 сам выполняет 205 и 206.
fn one_worker(name: &str) -> (PolygramApp, std::path::PathBuf) {
    let (mut app, directory) = factory(name);
    for id in ["205", "206"] {
        let mut config = app.sidebar.node_config(id);
        config.entity = NodeEntityKind::Department;
        app.sidebar.set_node_config(id, config);
    }
    let mut config = app.sidebar.node_config("1");
    config.claude.enabled = true;
    app.sidebar.set_node_config("1", config);
    (app, directory)
}

/// Отдел закончил ход в самой новой сессии.
fn department_answers(app: &mut PolygramApp, text: &str, status: SessionStatus) {
    let session = app.sidebar.chat_sessions("1").last().unwrap().id.clone();
    app.sidebar
        .sessions
        .get_mut("1")
        .unwrap()
        .last_mut()
        .unwrap()
        .open_cycles
        .clear();
    app.sidebar.complete_session(
        "1",
        &session,
        text.to_owned(),
        crate::app::id::unique_id("done"),
        Vec::new(),
        status,
    );
    app.return_answer("1", &session);
    app.tick_results();
    app.look_at_requests();
}

#[test]
fn a_department_does_its_linked_processes_as_one_worker() {
    let (mut app, directory) = one_worker("department_worker");
    assert_eq!(app.sidebar.node_config("1").entity, NodeEntityKind::Agent);
    let mut config = app.sidebar.node_config("1");
    config.claude.autopilot = true;
    app.sidebar.set_node_config("1", config);

    app.start_process("205").unwrap();
    let work = app.sidebar.chat_sessions("1")[0].id.clone();
    let task = app.sidebar.chats["1"][0].text.clone();
    assert!(
        task.contains("#205") && task.contains("ПОКАЗАТЕЛИ"),
        "{task}"
    );
    assert_eq!(
        app.run_line("205").unwrap().text,
        "Выполняет отдел «Узел 1»"
    );
    assert!(
        !app.allowed_message_targets("1")
            .iter()
            .any(|target| target.id == "205"),
        "сам себе Отдел задачу не шлёт"
    );
    assert!(
        app.start_process("206").is_err(),
        "второй процесс ждёт своей очереди"
    );

    let mark = serde_json::json!({"object_id": "205", "source_id": "1", "source_session": work, "values": [{"entry_id": "Тексты", "value": 1}]});
    assert_eq!(app.mark_result(&mark).unwrap()["pending"], true);
    department_answers(
        &mut app,
        "Готово: https://polygram.id/1",
        SessionStatus::Done,
    );

    let answer = app.sidebar.chats["205"].last().unwrap();
    assert_eq!(
        (answer.text.as_str(), answer.role),
        (
            "Готово: https://polygram.id/1",
            crate::app::sidebar::state::MessageRole::Agent
        )
    );
    assert!(answer
        .result
        .as_ref()
        .is_some_and(|card| card.state() == crate::app::sidebar::result_card::CardState::Accepted));
    // Принятый результат сам начал следующий процесс, и Отдел продолжает ту же сессию.
    assert_eq!(starts(&app, "206"), 1);
    assert_eq!(app.sidebar.chat_sessions("1").len(), 1);
    assert_eq!(
        app.sidebar.chat_sessions("1")[0]
            .own_work()
            .unwrap()
            .target_id,
        "206"
    );
    department_answers(&mut app, "Второй готов", SessionStatus::Done);
    assert_eq!(
        app.sidebar.chats["206"].last().unwrap().text,
        "Второй готов"
    );
    assert_eq!(
        app.sidebar.last_start("206").unwrap().status,
        SessionStatus::Done
    );

    // Новый круг начинается с чистой сессии.
    app.start_process("205").unwrap();
    assert_eq!(app.sidebar.chat_sessions("1").len(), 2);
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_busy_department_keeps_the_next_process_and_its_failure_is_seen() {
    let (mut app, directory) = one_worker("department_busy");
    app.start_process("205").unwrap();
    texts(&mut app, 1.0);
    assert_eq!(starts(&app, "206"), 0);
    assert_eq!(
        app.run_line("206").unwrap().text,
        "Начнёт, когда отдел закончит другой процесс"
    );

    // Пока Отдел ждёт человека, перезапуск Polygram работу Процесса не обрывает.
    app.sidebar.sessions.get_mut("1").unwrap()[0].status = SessionStatus::AwaitingHuman;
    app.sidebar.sessions.get_mut("205").unwrap()[0].status = SessionStatus::Running;
    assert!(!app.sidebar.interrupt_running_sessions(&[]));
    assert!(app
        .run_line("205")
        .unwrap()
        .text
        .contains("ждёт Вашего ответа"));

    department_answers(&mut app, "Не вышло", SessionStatus::Error);
    assert_eq!(
        app.sidebar.last_start("205").unwrap().status,
        SessionStatus::Error
    );
    assert_eq!(starts(&app, "206"), 1, "очередь дошла до следующего");
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_question_in_the_process_chat_is_answered_by_the_department() {
    let (mut app, directory) = one_worker("department_question");
    let target =
        crate::app::sidebar::model::SidebarTarget::resolve(&app.canvas.objects, Some("205"));
    app.sidebar.composer = "Как дела?".to_owned();
    app.submit_sidebar_text(&target);
    let session = app.sidebar.chat_sessions("1")[0].id.clone();
    assert!(app.person_wrote_to_process("1", &session));
    department_answers(&mut app, "Хорошо", SessionStatus::Done);
    assert_eq!(app.sidebar.chats["205"].last().unwrap().text, "Хорошо");
    // Разговор в чате Отдела остаётся там.
    app.sidebar.reopen_session("1", &session);
    department_answers(&mut app, "Это только Вам", SessionStatus::Done);
    assert_eq!(app.sidebar.chats["205"].last().unwrap().text, "Хорошо");

    let draft = crate::app::meetings::Draft {
        members: vec!["205".to_owned()],
        ..Default::default()
    };
    assert!(app
        .draft_refusal(&draft)
        .unwrap()
        .contains("отдел «Узел 1»"));
    assert!(app.check_executor("1", NodeEntityKind::Department).is_err());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

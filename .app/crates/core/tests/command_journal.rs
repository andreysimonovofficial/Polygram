//! Тесты журнала команд и собственных значений записей Запроса.

use polygram_core::{
    Command, Direction, Engine, MetricKind, MetricValue, NodeKind, Scope, StatusCode,
};

fn apply(engine: &mut Engine, command: Command) {
    engine.apply(Scope::Root, command).unwrap();
}

fn add_object(id: &str, kind: NodeKind, at: [i32; 2], parent: Option<&str>) -> Command {
    Command::AddObject {
        id: Some(id.to_owned()),
        name: id.to_owned(),
        kind,
        author: None,
        at: Some(at),
        parent: parent.map(str::to_owned),
        direction: None,
        icon: None,
        description: None,
    }
}

fn add_metric(
    object: &str,
    dir: Direction,
    id: &str,
    value: MetricValue,
    required: MetricValue,
) -> Command {
    Command::AddMetricEntry {
        object: object.to_owned(),
        dir,
        id: Some(id.to_owned()),
        metric_def: "widgets".to_owned(),
        name: id.to_owned(),
        value,
        required,
        max: None,
        fact: MetricValue::Null,
    }
}

fn set_value(object: &str, entry: &str, value: MetricValue) -> Command {
    Command::SetValue {
        object: object.to_owned(),
        entry: entry.to_owned(),
        value,
    }
}

fn entry_index(engine: &Engine, object: &str, entry: &str) -> usize {
    engine.find_entry(object, entry).unwrap().1.idx()
}

#[test]
fn journal_roundtrip_restores_state_without_duplicate_commands() {
    let commands = vec![
        Command::AddMetricDef {
            id: Some("widgets".to_owned()),
            name: "Детали".to_owned(),
            kind: MetricKind::Number,
            unit: "шт.".to_owned(),
            api: None,
        },
        add_object("department", NodeKind::Department, [0, 0], None),
        add_object("consumer", NodeKind::Process, [4, 8], Some("department")),
        add_object("producer", NodeKind::Process, [50, 0], None),
        add_metric(
            "consumer",
            Direction::Request,
            "output",
            MetricValue::Number(2.0),
            MetricValue::Number(8.0),
        ),
        add_metric(
            "producer",
            Direction::Result,
            "output",
            MetricValue::Number(10.0),
            MetricValue::Null,
        ),
        Command::Connect {
            from_object: "producer".to_owned(),
            from_entry: "output".to_owned(),
            to_object: "consumer".to_owned(),
            to_entry: "output".to_owned(),
            throughput: 50.0,
        },
        Command::MoveObject {
            object: "consumer".to_owned(),
            at: [6, 10],
        },
        set_value("producer", "output", MetricValue::Number(4.0)),
        Command::SetRequired {
            object: "consumer".to_owned(),
            entry: "output".to_owned(),
            required: MetricValue::Number(12.0),
        },
    ];

    let mut engine = Engine::new();
    for command in commands.iter().cloned() {
        apply(&mut engine, command);
    }
    assert_eq!(engine.command_journal(), commands);

    let expected_geometry = engine.geometry();
    let expected_dynamic = engine.dynamic_state();
    let exported = engine.command_journal().to_vec();
    let restored = Engine::from_command_journal(exported.clone()).unwrap();

    assert_eq!(restored.command_journal(), exported);
    assert_eq!(restored.geometry(), expected_geometry);
    assert_eq!(restored.dynamic_state(), expected_dynamic);

    let exported_again = restored.command_journal().to_vec();
    assert_eq!(exported_again, commands);
    let restored_again = Engine::from_command_journal(exported_again.clone()).unwrap();
    assert_eq!(restored_again.command_journal(), exported_again);
    assert_eq!(restored_again.geometry(), expected_geometry);
    assert_eq!(restored_again.dynamic_state(), expected_dynamic);
}

#[test]
fn failed_batch_journals_only_successful_durable_prefix() {
    let first = add_object("kept", NodeKind::Process, [0, 0], None);
    let mut engine = Engine::new();

    let error = engine
        .apply_batch(
            Scope::Root,
            vec![
                first.clone(),
                Command::FitCamera,
                Command::MoveObject {
                    object: "missing".to_owned(),
                    at: [10, 10],
                },
                add_object("skipped", NodeKind::Process, [20, 20], None),
            ],
        )
        .unwrap_err();

    assert_eq!(error.0, 2);
    assert_eq!(engine.command_journal(), &[first]);
    assert!(engine.find_object("kept").is_ok());
    assert!(engine.find_object("missing").is_err());
    assert!(engine.find_object("skipped").is_err());
}

#[test]
fn transient_commands_are_not_journaled() {
    let mut engine = Engine::new();
    let commands = vec![
        Command::FitCamera,
        Command::AutoScreenshot { enabled: true },
        Command::RestartServer,
        Command::ChangePort { port: 8080 },
        Command::Shutdown,
        Command::ReloadConfig,
        Command::VirtualMouseMove { x: 10, y: 20 },
        Command::VirtualKeyboardType {
            text: "text".to_owned(),
        },
        Command::VirtualDrag {
            object_id: "object".to_owned(),
            to_x: 30,
            to_y: 40,
        },
    ];

    engine.apply_batch(Scope::Root, commands).unwrap();

    assert!(engine.command_journal().is_empty());
}

#[test]
fn request_fact_is_read_only_and_requires_linked_supply() {
    let mut engine = Engine::new();
    apply(
        &mut engine,
        Command::AddMetricDef {
            id: Some("widgets".to_owned()),
            name: "Детали".to_owned(),
            kind: MetricKind::Number,
            unit: "шт.".to_owned(),
            api: None,
        },
    );
    apply(
        &mut engine,
        add_object("consumer", NodeKind::Process, [0, 0], None),
    );
    apply(
        &mut engine,
        add_metric(
            "consumer",
            Direction::Request,
            "output",
            MetricValue::Null,
            MetricValue::Number(10.0),
        ),
    );
    let request = entry_index(&engine, "consumer", "output");

    assert_eq!(engine.values().status[request], StatusCode::Expected);

    assert!(
        engine
            .apply(
                Scope::Root,
                set_value("consumer", "output", MetricValue::Number(6.0)),
            )
            .is_err()
    );
    assert_eq!(engine.values().status[request], StatusCode::Expected);
    assert_eq!(engine.values().supplied[request], MetricValue::Number(0.0));

    apply(
        &mut engine,
        add_object("producer", NodeKind::Process, [20, 0], None),
    );
    apply(
        &mut engine,
        add_metric(
            "producer",
            Direction::Result,
            "output",
            MetricValue::Number(10.0),
            MetricValue::Null,
        ),
    );
    apply(
        &mut engine,
        Command::Connect {
            from_object: "producer".to_owned(),
            from_entry: "output".to_owned(),
            to_object: "consumer".to_owned(),
            to_entry: "output".to_owned(),
            throughput: 100.0,
        },
    );
    assert_eq!(engine.values().status[request], StatusCode::Ok);
    assert_eq!(engine.values().supplied[request], MetricValue::Number(10.0));

    apply(
        &mut engine,
        set_value("producer", "output", MetricValue::Number(6.0)),
    );
    assert_eq!(engine.values().status[request], StatusCode::Expected);
    assert_eq!(engine.values().supplied[request], MetricValue::Number(6.0));
}

#[test]
fn linked_supply_is_full_and_request_never_becomes_surplus() {
    let mut engine = Engine::new();
    let setup = vec![
        Command::AddMetricDef {
            id: Some("widgets".to_owned()),
            name: "Детали".to_owned(),
            kind: MetricKind::Number,
            unit: "шт.".to_owned(),
            api: None,
        },
        add_object("producer", NodeKind::Process, [0, 0], None),
        add_object("consumer", NodeKind::Process, [40, 0], None),
        add_metric(
            "producer",
            Direction::Result,
            "output",
            MetricValue::Number(6.0),
            MetricValue::Null,
        ),
        add_metric(
            "consumer",
            Direction::Request,
            "output",
            MetricValue::Number(2.0),
            MetricValue::Number(10.0),
        ),
        Command::Connect {
            from_object: "producer".to_owned(),
            from_entry: "output".to_owned(),
            to_object: "consumer".to_owned(),
            to_entry: "output".to_owned(),
            throughput: 50.0,
        },
    ];
    engine.apply_batch(Scope::Root, setup).unwrap();
    let request = entry_index(&engine, "consumer", "output");

    assert_eq!(engine.values().status[request], StatusCode::Expected);
    assert_eq!(engine.values().supplied[request], MetricValue::Number(6.0));

    assert!(
        engine
            .apply(
                Scope::Root,
                set_value("consumer", "output", MetricValue::Number(7.0)),
            )
            .is_err()
    );
    assert_eq!(engine.values().supplied[request], MetricValue::Number(6.0));

    apply(
        &mut engine,
        set_value("producer", "output", MetricValue::Number(10.0)),
    );
    assert_eq!(engine.values().status[request], StatusCode::Ok);
    assert_eq!(engine.values().supplied[request], MetricValue::Number(10.0));

    apply(
        &mut engine,
        set_value("producer", "output", MetricValue::Number(12.0)),
    );
    assert_eq!(engine.values().status[request], StatusCode::Ok);
    assert_eq!(engine.values().supplied[request], MetricValue::Number(12.0));
}

#[test]
fn removing_metric_detaches_all_of_its_edges() {
    let mut engine = Engine::new();
    engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddMetricDef {
                    id: Some("widgets".to_owned()),
                    name: "Детали".to_owned(),
                    kind: MetricKind::Number,
                    unit: "шт.".to_owned(),
                    api: None,
                },
                add_object("producer", NodeKind::Process, [0, 0], None),
                add_object("consumer", NodeKind::Process, [40, 0], None),
                add_metric(
                    "producer",
                    Direction::Result,
                    "output",
                    MetricValue::Number(6.0),
                    MetricValue::Null,
                ),
                add_metric(
                    "consumer",
                    Direction::Request,
                    "output",
                    MetricValue::Null,
                    MetricValue::Number(10.0),
                ),
                Command::Connect {
                    from_object: "producer".to_owned(),
                    from_entry: "output".to_owned(),
                    to_object: "consumer".to_owned(),
                    to_entry: "output".to_owned(),
                    throughput: 100.0,
                },
            ],
        )
        .unwrap();

    apply(
        &mut engine,
        Command::RemoveMetricEntry {
            object: "producer".to_owned(),
            entry: "output".to_owned(),
        },
    );
    assert!(engine.find_entry("producer", "output").is_err());
    let (_, need) = engine.find_entry("consumer", "output").unwrap();
    assert!(engine.find_entry("consumer", "output").is_ok());
    assert_eq!(
        engine.values().supplied[need.idx()],
        MetricValue::Number(0.0)
    );
    assert_eq!(engine.hierarchy().live_edges().count(), 0);
}

#[test]
fn removing_department_removes_recursive_descendants_and_edges() {
    let mut engine = Engine::new();
    engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddMetricDef {
                    id: Some("widgets".to_owned()),
                    name: "Детали".to_owned(),
                    kind: MetricKind::Number,
                    unit: "шт.".to_owned(),
                    api: None,
                },
                add_object("root", NodeKind::Department, [0, 0], None),
                add_object("child", NodeKind::Department, [4, 4], Some("root")),
                add_object("producer", NodeKind::Process, [8, 8], Some("child")),
                add_object("external", NodeKind::Process, [100, 0], None),
                add_metric(
                    "producer",
                    Direction::Result,
                    "output",
                    MetricValue::Number(6.0),
                    MetricValue::Null,
                ),
                add_metric(
                    "external",
                    Direction::Request,
                    "output",
                    MetricValue::Null,
                    MetricValue::Number(10.0),
                ),
                Command::Connect {
                    from_object: "producer".to_owned(),
                    from_entry: "output".to_owned(),
                    to_object: "external".to_owned(),
                    to_entry: "output".to_owned(),
                    throughput: 100.0,
                },
            ],
        )
        .unwrap();

    apply(
        &mut engine,
        Command::RemoveObject {
            object: "root".to_owned(),
        },
    );
    for object in ["root", "child", "producer"] {
        assert!(
            engine.find_object(object).is_err(),
            "{object} must be removed"
        );
    }
    assert!(engine.find_object("external").is_ok());
    assert!(engine.find_entry("external", "output").is_ok());
    assert_eq!(engine.hierarchy().live_edges().count(), 0);
}

#[test]
fn adding_metrics_and_edges_after_deletions_preserves_slot_capacity() {
    let mut engine = Engine::new();
    engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddMetricDef {
                    id: Some("widgets".to_owned()),
                    name: "Детали".to_owned(),
                    kind: MetricKind::Number,
                    unit: "шт.".to_owned(),
                    api: None,
                },
                add_object("producer", NodeKind::Process, [0, 0], None),
                add_object("consumer", NodeKind::Process, [40, 0], None),
                add_metric(
                    "producer",
                    Direction::Result,
                    "output",
                    MetricValue::Number(2.0),
                    MetricValue::Null,
                ),
                add_metric(
                    "consumer",
                    Direction::Request,
                    "output",
                    MetricValue::Null,
                    MetricValue::Number(10.0),
                ),
                Command::Connect {
                    from_object: "producer".to_owned(),
                    from_entry: "output".to_owned(),
                    to_object: "consumer".to_owned(),
                    to_entry: "output".to_owned(),
                    throughput: 100.0,
                },
            ],
        )
        .unwrap();
    apply(
        &mut engine,
        Command::RemoveMetricEntry {
            object: "producer".to_owned(),
            entry: "output".to_owned(),
        },
    );
    engine
        .apply_batch(
            Scope::Root,
            vec![
                add_metric(
                    "producer",
                    Direction::Result,
                    "output",
                    MetricValue::Number(6.0),
                    MetricValue::Null,
                ),
                Command::Connect {
                    from_object: "producer".to_owned(),
                    from_entry: "output".to_owned(),
                    to_object: "consumer".to_owned(),
                    to_entry: "output".to_owned(),
                    throughput: 100.0,
                },
            ],
        )
        .unwrap();
    let (_, need) = engine.find_entry("consumer", "output").unwrap();
    assert_eq!(
        engine.values().supplied[need.idx()],
        MetricValue::Number(6.0)
    );
    assert_eq!(engine.hierarchy().live_edges().count(), 1);
}

#[test]
fn metric_rename_changes_only_title_and_survives_journal_restore() {
    let mut engine = Engine::new();
    engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddMetricDef {
                    id: Some("widgets".to_owned()),
                    name: "Детали".to_owned(),
                    kind: MetricKind::Number,
                    unit: "шт.".to_owned(),
                    api: None,
                },
                add_object("process", NodeKind::Process, [0, 0], None),
                add_metric(
                    "process",
                    Direction::Result,
                    "views",
                    MetricValue::Number(1.0),
                    MetricValue::Null,
                ),
            ],
        )
        .unwrap();
    apply(
        &mut engine,
        Command::RenameMetricEntry {
            object: "process".to_owned(),
            entry: "views".to_owned(),
            name: "Просмотры".to_owned(),
        },
    );

    let restored = Engine::from_command_journal(engine.command_journal().to_vec()).unwrap();
    let geometry = restored.geometry();
    let process = geometry
        .objects
        .iter()
        .find(|object| object.id == "process")
        .unwrap();
    assert_eq!(process.results[0].name, "views");
    assert_eq!(process.results[0].title, "Просмотры");
}

#[test]
fn object_descriptions_roundtrip_through_command_journal() {
    let mut engine = Engine::new();
    apply(
        &mut engine,
        add_object("department", NodeKind::Department, [0, 0], None),
    );
    apply(
        &mut engine,
        add_object("process", NodeKind::Process, [10, 0], Some("department")),
    );
    apply(
        &mut engine,
        Command::SetObjectDescription {
            object: "department".to_owned(),
            description: "  Отдел публикаций\nКонтекст команды  ".to_owned(),
        },
    );
    apply(
        &mut engine,
        Command::SetObjectDescription {
            object: "process".to_owned(),
            description: "Проверка текстового описания".to_owned(),
        },
    );

    let restored = Engine::from_command_journal(engine.command_journal().to_vec()).unwrap();
    let geometry = restored.geometry();
    let department = geometry
        .objects
        .iter()
        .find(|object| object.id == "department")
        .unwrap();
    let process = geometry
        .objects
        .iter()
        .find(|object| object.id == "process")
        .unwrap();
    assert_eq!(department.description, "Отдел публикаций\nКонтекст команды");
    assert_eq!(process.description, "Проверка текстового описания");

    let mut restored = restored;
    apply(
        &mut restored,
        Command::SetObjectDescription {
            object: "process".to_owned(),
            description: String::new(),
        },
    );
    let restored = Engine::from_command_journal(restored.command_journal().to_vec()).unwrap();
    let geometry = restored.geometry();
    let process = geometry
        .objects
        .iter()
        .find(|object| object.id == "process")
        .unwrap();
    assert!(process.description.is_empty());
}

#[test]
fn entry_descriptions_are_independent_for_same_id_in_request_and_result() {
    let mut engine = Engine::new();
    engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddMetricDef {
                    id: Some("widgets".to_owned()),
                    name: "Детали".to_owned(),
                    kind: MetricKind::Number,
                    unit: "шт.".to_owned(),
                    api: None,
                },
                add_object("process", NodeKind::Process, [0, 0], None),
                add_metric(
                    "process",
                    Direction::Request,
                    "shared",
                    MetricValue::Null,
                    MetricValue::Number(1.0),
                ),
                add_metric(
                    "process",
                    Direction::Result,
                    "shared",
                    MetricValue::Number(1.0),
                    MetricValue::Null,
                ),
                Command::SetEntryDescription {
                    object: "process".to_owned(),
                    entry: "shared".to_owned(),
                    direction: Direction::Request,
                    description: "Условие запуска".to_owned(),
                },
                Command::SetEntryDescription {
                    object: "process".to_owned(),
                    entry: "shared".to_owned(),
                    direction: Direction::Result,
                    description: "Доказательство результата".to_owned(),
                },
            ],
        )
        .unwrap();

    let restored = Engine::from_command_journal(engine.command_journal().to_vec()).unwrap();
    let geometry = restored.geometry();
    let process = geometry
        .objects
        .iter()
        .find(|object| object.id == "process")
        .unwrap();
    assert_eq!(process.requests[0].description, "Условие запуска");
    assert_eq!(process.results[0].description, "Доказательство результата");
    assert_ne!(process.requests[0].ix, process.results[0].ix);
}

#[test]
fn description_commands_validate_target_without_journaling_errors() {
    let mut engine = Engine::new();
    engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddMetricDef {
                    id: Some("widgets".to_owned()),
                    name: "Детали".to_owned(),
                    kind: MetricKind::Number,
                    unit: "шт.".to_owned(),
                    api: None,
                },
                add_object("process", NodeKind::Process, [0, 0], None),
                add_metric(
                    "process",
                    Direction::Result,
                    "shared",
                    MetricValue::Number(1.0),
                    MetricValue::Null,
                ),
                Command::SetEntryDescription {
                    object: "process".to_owned(),
                    entry: "shared".to_owned(),
                    direction: Direction::Result,
                    description: "Описание".to_owned(),
                },
            ],
        )
        .unwrap();
    let journal_len = engine.command_journal().len();
    assert!(
        engine
            .apply(
                Scope::Root,
                Command::SetEntryDescription {
                    object: "process".to_owned(),
                    entry: "shared".to_owned(),
                    direction: Direction::Request,
                    description: "Не та сторона".to_owned(),
                }
            )
            .is_err()
    );
    assert!(
        engine
            .apply(
                Scope::Root,
                Command::SetObjectDescription {
                    object: "shared".to_owned(),
                    description: "Не объектная запись".to_owned(),
                }
            )
            .is_err()
    );
    assert_eq!(engine.command_journal().len(), journal_len);
    let (_, entry_ix) = engine
        .find_entry_in_direction("process", "shared", Direction::Result)
        .unwrap();
    assert_eq!(
        engine.hierarchy().object_metric(entry_ix).description,
        "Описание"
    );
}

#[test]
fn a_renamed_metric_connects_but_another_kind_or_unit_does_not() {
    let mut engine = Engine::new();
    engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddMetricDef {
                    id: Some("widgets".to_owned()),
                    name: "Детали".to_owned(),
                    kind: MetricKind::Number,
                    unit: "шт.".to_owned(),
                    api: None,
                },
                add_object("producer", NodeKind::Process, [0, 0], None),
                add_object("consumer", NodeKind::Process, [40, 0], None),
                add_metric(
                    "producer",
                    Direction::Result,
                    "output",
                    MetricValue::Number(1.0),
                    MetricValue::Null,
                ),
                Command::AddMetricEntry {
                    object: "consumer".to_owned(),
                    dir: Direction::Request,
                    id: Some("another_name".to_owned()),
                    metric_def: "widgets".to_owned(),
                    name: "Другое имя".to_owned(),
                    value: MetricValue::Null,
                    required: MetricValue::Number(1.0),
                    max: None,
                    fact: MetricValue::Null,
                },
            ],
        )
        .unwrap();

    for (id, kind, unit) in [("money", MetricKind::Number, "$"), ("words", MetricKind::Text, "")] {
        engine
            .apply_batch(
                Scope::Root,
                vec![
                    Command::AddMetricDef { id: Some(id.to_owned()), name: id.to_owned(), kind, unit: unit.to_owned(), api: None },
                    Command::AddMetricEntry {
                        object: "consumer".to_owned(),
                        dir: Direction::Request,
                        id: Some(id.to_owned()),
                        metric_def: id.to_owned(),
                        name: id.to_owned(),
                        value: MetricValue::Null,
                        required: MetricValue::Null,
                        max: None,
                        fact: MetricValue::Null,
                    },
                ],
            )
            .unwrap();
    }
    let mut connect = |entry: &str| {
        engine.apply(
            Scope::Root,
            Command::Connect {
                from_object: "producer".to_owned(),
                from_entry: "output".to_owned(),
                to_object: "consumer".to_owned(),
                to_entry: entry.to_owned(),
                throughput: 100.0,
            },
        )
    };
    assert!(connect("money").is_err(), "штуки не складываются с долларами");
    assert!(connect("words").is_err());
    connect("another_name").unwrap();
    assert_eq!(engine.hierarchy().live_edges().count(), 1);
}

#[test]
fn result_plan_is_sum_of_target_request_plans() {
    let mut engine = Engine::new();
    engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddMetricDef {
                    id: Some("widgets".to_owned()),
                    name: "Детали".to_owned(),
                    kind: MetricKind::Number,
                    unit: "шт.".to_owned(),
                    api: None,
                },
                add_object("producer", NodeKind::Process, [0, 0], None),
                add_object("consumer_a", NodeKind::Process, [40, 0], None),
                add_object("consumer_b", NodeKind::Process, [80, 0], None),
                add_metric(
                    "producer",
                    Direction::Result,
                    "output",
                    MetricValue::Number(8.0),
                    MetricValue::Null,
                ),
                add_metric(
                    "consumer_a",
                    Direction::Request,
                    "output",
                    MetricValue::Null,
                    MetricValue::Number(3.0),
                ),
                add_metric(
                    "consumer_b",
                    Direction::Request,
                    "output",
                    MetricValue::Null,
                    MetricValue::Number(5.0),
                ),
                Command::Connect {
                    from_object: "producer".to_owned(),
                    from_entry: "output".to_owned(),
                    to_object: "consumer_a".to_owned(),
                    to_entry: "output".to_owned(),
                    throughput: 25.0,
                },
                Command::Connect {
                    from_object: "producer".to_owned(),
                    from_entry: "output".to_owned(),
                    to_object: "consumer_b".to_owned(),
                    to_entry: "output".to_owned(),
                    throughput: 75.0,
                },
            ],
        )
        .unwrap();
    let result = entry_index(&engine, "producer", "output");
    let request_a = entry_index(&engine, "consumer_a", "output");
    assert_eq!(engine.values().required[result], MetricValue::Number(8.0));
    assert_eq!(engine.values().status[result], StatusCode::Ok);
    assert_eq!(engine.values().value[request_a], MetricValue::Number(8.0));
    assert_eq!(engine.values().status[request_a], StatusCode::Ok);

    apply(
        &mut engine,
        set_value("producer", "output", MetricValue::Number(10.0)),
    );
    assert_eq!(engine.values().status[result], StatusCode::Surplus);
    apply(
        &mut engine,
        Command::Disconnect {
            from_object: "producer".to_owned(),
            from_entry: "output".to_owned(),
            to_object: "consumer_a".to_owned(),
            to_entry: "output".to_owned(),
        },
    );
    apply(
        &mut engine,
        Command::Disconnect {
            from_object: "producer".to_owned(),
            from_entry: "output".to_owned(),
            to_object: "consumer_b".to_owned(),
            to_entry: "output".to_owned(),
        },
    );
    assert_eq!(engine.values().required[result], MetricValue::Number(0.0));
    assert_eq!(engine.values().status[result], StatusCode::Surplus);
}

#[test]
fn metrics_cannot_be_added_to_department() {
    let mut engine = Engine::new();
    engine
        .apply_batch(
            Scope::Root,
            vec![
                Command::AddMetricDef {
                    id: Some("widgets".to_owned()),
                    name: "Детали".to_owned(),
                    kind: MetricKind::Number,
                    unit: "шт.".to_owned(),
                    api: None,
                },
                add_object("department", NodeKind::Department, [0, 0], None),
            ],
        )
        .unwrap();
    assert!(
        engine
            .apply(
                Scope::Root,
                add_metric(
                    "department",
                    Direction::Request,
                    "output",
                    MetricValue::Null,
                    MetricValue::Number(1.0),
                )
            )
            .is_err()
    );
}

#[test]
fn legacy_journal_migrates_request_values_and_skips_only_invalid_edges() {
    let commands = vec![
        Command::AddMetricDef {
            id: Some("widgets".to_owned()),
            name: "Детали".to_owned(),
            kind: MetricKind::Number,
            unit: "шт.".to_owned(),
            api: None,
        },
        Command::AddMetricDef {
            id: Some("money".to_owned()),
            name: "Деньги".to_owned(),
            kind: MetricKind::Number,
            unit: "$".to_owned(),
            api: None,
        },
        add_object("producer", NodeKind::Process, [0, 0], None),
        add_object("consumer", NodeKind::Process, [40, 0], None),
        add_metric(
            "producer",
            Direction::Result,
            "output",
            MetricValue::Number(6.0),
            MetricValue::Null,
        ),
        add_metric(
            "consumer",
            Direction::Request,
            "output",
            MetricValue::Null,
            MetricValue::Number(10.0),
        ),
        set_value("consumer", "output", MetricValue::Number(7.0)),
        Command::AddMetricEntry {
            object: "consumer".to_owned(),
            dir: Direction::Request,
            id: Some("other".to_owned()),
            metric_def: "money".to_owned(),
            name: "Другое имя".to_owned(),
            value: MetricValue::Null,
            required: MetricValue::Number(1.0),
            max: None,
            fact: MetricValue::Null,
        },
        Command::Connect {
            from_object: "producer".to_owned(),
            from_entry: "output".to_owned(),
            to_object: "consumer".to_owned(),
            to_entry: "other".to_owned(),
            throughput: 100.0,
        },
        Command::Connect {
            from_object: "producer".to_owned(),
            from_entry: "output".to_owned(),
            to_object: "consumer".to_owned(),
            to_entry: "output".to_owned(),
            throughput: 100.0,
        },
    ];
    assert!(Engine::from_command_journal(commands.clone()).is_err());
    let (engine, warnings) = Engine::from_command_journal_migrating(commands).unwrap();
    assert!(warnings.len() >= 2);
    let request = entry_index(&engine, "consumer", "output");
    assert_eq!(engine.values().required[request], MetricValue::Number(7.0));
    assert_eq!(engine.values().value[request], MetricValue::Number(6.0));
    assert_eq!(engine.hierarchy().live_edges().count(), 1);
    assert!(engine.hierarchy().find_object("producer").is_some());
    assert!(engine.hierarchy().find_object("consumer").is_some());
}

#[test]
fn tracked_legacy_workspace_replays_to_completion() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("polygram.workspace.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let commands: Vec<Command> = serde_json::from_value(value["commands"].clone()).unwrap();
    let debug_commands = commands.clone();
    let (engine, _warnings) =
        Engine::from_command_journal_migrating(commands).unwrap_or_else(|(index, error)| {
            panic!(
                "workspace migration failed at {index}: {error}; command={:?}",
                debug_commands[index]
            )
        });
    assert!(!engine.command_journal().is_empty());
}

#[test]
fn legacy_department_metric_does_not_erase_whole_workspace() {
    let commands = vec![
        Command::AddMetricDef {
            id: Some("widgets".to_owned()),
            name: "Детали".to_owned(),
            kind: MetricKind::Number,
            unit: "шт.".to_owned(),
            api: None,
        },
        add_object("department", NodeKind::Department, [0, 0], None),
        add_metric(
            "department",
            Direction::Request,
            "output",
            MetricValue::Null,
            MetricValue::Number(1.0),
        ),
        Command::SetRequired {
            object: "department".to_owned(),
            entry: "output".to_owned(),
            required: MetricValue::Number(2.0),
        },
    ];
    let (engine, warnings) = Engine::from_command_journal_migrating(commands).unwrap();
    assert!(!warnings.is_empty());
    assert!(engine.hierarchy().find_object("department").is_some());
    assert!(engine.find_entry("department", "output").is_err());
}

#[test]
fn metrics_of_removed_kinds_open_as_numbers_without_losing_values() {
    use polygram_core::MetricValue::Number;
    for kind in ["money", "time", "formula", "timestamp"] {
        let command: Command = serde_json::from_value(serde_json::json!({
            "cmd": "add_metric_def", "id": "m", "name": "Выручка", "kind": kind, "unit": "$", "api": null
        }))
        .unwrap();
        let Command::AddMetricDef { kind, unit, .. } = command else {
            panic!("ожидалось определение показателя");
        };
        assert_eq!((kind, unit.as_str()), (MetricKind::Number, "$"));
    }
    let read = |json: &str| serde_json::from_str::<MetricValue>(json).unwrap();
    assert_eq!(read(r#"{"kind":"Money","value":1250}"#), Number(1250.0));
    assert_eq!(read(r#"{"kind":"Money","value":-3}"#), Number(-3.0));
    assert_eq!(read(r#"{"kind":"Number","value":19.99}"#).to_string(), "19,99");
    assert_eq!(Number(0.1 + 0.2).to_string(), "0,3");
    assert_eq!(Number(-0.0).to_string(), "0");
}

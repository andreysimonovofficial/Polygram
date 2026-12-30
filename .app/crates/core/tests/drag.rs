//! Тесты чистой доменной логики дроп объекта (compute_object_drop_commands, compute_metric_drop).
use polygram_core::drag_domain::{
    compute_metric_drop, compute_metric_drop_object, compute_object_drop_commands_with_target,
    MetricDropContext, ObjectDropContext,
};
use polygram_core::geometry::{EdgeGeom, EntryGeom, Geometry, ObjectGeom};
use polygram_core::layout::Rect;
use polygram_core::types::{ContainerDirection, Direction, MetricKind, MetricValue, NodeKind};
use polygram_core::{Command, Engine, Scope};

fn obj(id: &str, x: i32, y: i32, w: i32, h: i32, kind: NodeKind) -> ObjectGeom {
    ObjectGeom {
        ix: 0,
        id: id.to_owned(),
        name: id.to_owned(),
        kind,
        rect: Rect::new(x, y, w, h),
        direction: None,
        requests: vec![],
        results: vec![],
        parent: None,
        icon: String::new(),
        description: String::new(),
    }
}

fn geometry_with(objects: Vec<ObjectGeom>) -> Geometry {
    Geometry {
        rev: 1,
        objects,
        edges: vec![],
    }
}

/// Извлечь ID только что созданного Процесса из первой команды AddObject.
/// ID должен быть числом и не дублировать nenhum из существующих `existing`.
fn new_process_id(commands: &[Command], existing: &[&str]) -> String {
    match &commands[0] {
        Command::AddObject { id, kind, .. } => {
            assert_eq!(*kind, NodeKind::Process);
            let id = id.clone().expect("AddObject processes must have an id");
            assert!(
                id.chars().all(char::is_numeric),
                "ID процесса должен быть числом, получен: {id}"
            );
            assert!(
                !existing.iter().any(|e| *e == id),
                "ID процесса не должен дублировать существующий объект: {id}"
            );
            id
        }
        other => panic!("expected AddObject, got {:?}", other),
    }
}

#[test]
fn reorder_metric_entry_moves_within_requests() {
    let mut e = Engine::new();
    e.apply(
        Scope::Root,
        polygram_core::Command::AddObject {
            id: Some("a".into()),
            name: "a".into(),
            kind: polygram_core::types::NodeKind::Process,
            at: None,
            parent: None,
            direction: None,
            author: None,
            icon: None,
            description: None,
        },
    )
    .unwrap();
    e.apply(
        Scope::Root,
        polygram_core::Command::AddMetricDef {
            id: Some("md1".into()),
            name: "md1".into(),
            kind: MetricKind::Number,
            unit: "ед.".into(),
            api: None,
        },
    )
    .unwrap();
    // Добавляем три запроса: r1, r2, r3
    for name in ["r1", "r2", "r3"] {
        e.apply(
            Scope::Root,
            polygram_core::Command::AddMetricEntry {
                object: "a".into(),
                dir: Direction::Request,
                id: Some(name.into()),
                metric_def: "md1".into(),
                name: String::new(),
                value: MetricValue::Null,
                required: MetricValue::Null,
                max: None,
                fact: MetricValue::Null,
            },
        )
        .unwrap();
    }

    let geom = e.geometry();
    let obj = geom.objects.iter().find(|o| o.id == "a").unwrap();
    assert_eq!(
        obj.requests
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        vec!["r1", "r2", "r3"]
    );

    // Перемещаем r3 (индекс 2) на позицию 0
    e.apply(
        Scope::Root,
        polygram_core::Command::ReorderMetricEntry {
            object: "a".into(),
            dir: Direction::Request,
            from_ix: 2,
            to_ix: 0,
        },
    )
    .unwrap();

    let geom = e.geometry();
    let obj = geom.objects.iter().find(|o| o.id == "a").unwrap();
    assert_eq!(
        obj.requests
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        vec!["r3", "r1", "r2"]
    );
}

#[test]
fn reorder_metric_entry_moves_within_outputs() {
    let mut e = Engine::new();
    e.apply(
        Scope::Root,
        polygram_core::Command::AddObject {
            id: Some("a".into()),
            name: "a".into(),
            kind: polygram_core::types::NodeKind::Process,
            at: None,
            parent: None,
            direction: None,
            author: None,
            icon: None,
            description: None,
        },
    )
    .unwrap();
    e.apply(
        Scope::Root,
        polygram_core::Command::AddMetricDef {
            id: Some("md1".into()),
            name: "md1".into(),
            kind: MetricKind::Number,
            unit: "ед.".into(),
            api: None,
        },
    )
    .unwrap();
    for name in ["o1", "o2", "o3"] {
        e.apply(
            Scope::Root,
            polygram_core::Command::AddMetricEntry {
                object: "a".into(),
                dir: Direction::Result,
                id: Some(name.into()),
                metric_def: "md1".into(),
                name: String::new(),
                value: MetricValue::Null,
                required: MetricValue::Null,
                max: None,
                fact: MetricValue::Null,
            },
        )
        .unwrap();
    }

    let geom = e.geometry();
    let obj = geom.objects.iter().find(|o| o.id == "a").unwrap();
    assert_eq!(
        obj.results
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        vec!["o1", "o2", "o3"]
    );

    // Перемещаем o1 (индекс 0) на позицию 2
    e.apply(
        Scope::Root,
        polygram_core::Command::ReorderMetricEntry {
            object: "a".into(),
            dir: Direction::Result,
            from_ix: 0,
            to_ix: 2,
        },
    )
    .unwrap();

    let geom = e.geometry();
    let obj = geom.objects.iter().find(|o| o.id == "a").unwrap();
    assert_eq!(
        obj.results
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        vec!["o2", "o3", "o1"]
    );
}

#[test]
fn reorder_metric_entry_same_index_noop() {
    let mut e = Engine::new();
    e.apply(
        Scope::Root,
        polygram_core::Command::AddObject {
            id: Some("a".into()),
            name: "a".into(),
            kind: polygram_core::types::NodeKind::Process,
            at: None,
            parent: None,
            direction: None,
            author: None,
            icon: None,
            description: None,
        },
    )
    .unwrap();
    e.apply(
        Scope::Root,
        polygram_core::Command::AddMetricDef {
            id: Some("md1".into()),
            name: "md1".into(),
            kind: MetricKind::Number,
            unit: "ед.".into(),
            api: None,
        },
    )
    .unwrap();
    e.apply(
        Scope::Root,
        polygram_core::Command::AddMetricEntry {
            object: "a".into(),
            dir: Direction::Request,
            id: Some("r1".into()),
            metric_def: "md1".into(),
            name: String::new(),
            value: MetricValue::Null,
            required: MetricValue::Null,
            max: None,
            fact: MetricValue::Null,
        },
    )
    .unwrap();

    // Перемещение на ту же позицию — нетоп
    e.apply(
        Scope::Root,
        polygram_core::Command::ReorderMetricEntry {
            object: "a".into(),
            dir: Direction::Request,
            from_ix: 0,
            to_ix: 0,
        },
    )
    .unwrap();

    let geom = e.geometry();
    let obj = geom.objects.iter().find(|o| o.id == "a").unwrap();
    assert_eq!(
        obj.requests
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        vec!["r1"]
    );
}

#[test]
fn metric_drop_adds_entry_and_connects() {
    // источник A с результатом "energy", цель B без показателей.
    let geometry = geometry_with(vec![
        obj("a", 0, 0, 2, 2, NodeKind::Process),
        obj("b", 5, 5, 2, 2, NodeKind::Process),
    ]);

    let ctx = MetricDropContext {
        geometry,
        source_object: "a".to_owned(),
        source_dir: Direction::Result,
        entry_name: "energy".to_owned(),
        target_id: "b".to_owned(),
    };

    let cmds = compute_metric_drop(&ctx);
    assert_eq!(cmds.len(), 2);

    // Первая команда — добавить запись в цель (противоположное направление).
    match &cmds[0] {
        Command::AddMetricEntry {
            object,
            dir,
            metric_def,
            name,
            ..
        } => {
            assert_eq!(object, "b");
            assert_eq!(*dir, Direction::Request); // источник Result -> цель Request
            assert_eq!(metric_def, "energy");
            assert_eq!(name, "energy");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }

    // Вторая команда — связь из источника Result в цель Request.
    match &cmds[1] {
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            throughput,
        } => {
            assert_eq!(from_object, "a");
            assert_eq!(from_entry, "energy");
            assert_eq!(to_object, "b");
            assert_eq!(to_entry, "energy");
            assert_eq!(*throughput, 100.0);
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn metric_drop_same_object_noop() {
    let geometry = geometry_with(vec![obj("a", 0, 0, 2, 2, NodeKind::Process)]);

    let ctx = MetricDropContext {
        geometry,
        source_object: "a".to_owned(),
        source_dir: Direction::Result,
        entry_name: "energy".to_owned(),
        target_id: "a".to_owned(),
    };

    let cmds = compute_metric_drop(&ctx);
    assert!(cmds.is_empty());
}

#[test]
fn metric_drop_target_not_process_noop() {
    let geometry = geometry_with(vec![
        obj("a", 0, 0, 2, 2, NodeKind::Process),
        obj("d", 5, 5, 4, 4, NodeKind::Department),
    ]);

    let ctx = MetricDropContext {
        geometry,
        source_object: "a".to_owned(),
        source_dir: Direction::Result,
        entry_name: "energy".to_owned(),
        target_id: "d".to_owned(),
    };

    let cmds = compute_metric_drop(&ctx);
    assert!(cmds.is_empty());
}

#[test]
fn metric_drop_target_already_has_entry_only_connects() {
    // цель уже имеет запись с таким именем в противоположном направлении — только Connect, без AddMetricEntry.
    let geometry = geometry_with(vec![
        obj("a", 0, 0, 2, 2, NodeKind::Process),
        ObjectGeom {
            ix: 0,
            id: "b".to_owned(),
            name: "b".to_owned(),
            kind: NodeKind::Process,
            rect: Rect::new(5, 5, 2, 2),
            direction: None,
            requests: vec![polygram_core::geometry::EntryGeom {
                ix: 0,
                name: "energy".to_owned(),
                title: "energy".to_owned(),
                value: MetricValue::Null,
                supplied: MetricValue::Null,
                unit: String::new(),
                description: String::new(),
            }],
            results: vec![],
            parent: None,
            icon: String::new(),
            description: String::new(),
        },
    ]);

    let ctx = MetricDropContext {
        geometry,
        source_object: "a".to_owned(),
        source_dir: Direction::Result,
        entry_name: "energy".to_owned(),
        target_id: "b".to_owned(),
    };

    let cmds = compute_metric_drop(&ctx);
    assert_eq!(cmds.len(), 1);
    match &cmds[0] {
        Command::Connect { from_object, .. } => assert_eq!(from_object, "a"),
        other => panic!("expected Connect, got {:?}", other),
    }
}

// --- Tests for compute_object_drop_commands ---

fn dept_obj(id: &str, x: i32, y: i32, w: i32, h: i32) -> ObjectGeom {
    ObjectGeom {
        ix: 0,
        id: id.to_owned(),
        name: id.to_owned(),
        kind: NodeKind::Department,
        rect: Rect::new(x, y, w, h),
        direction: None,
        requests: vec![],
        results: vec![],
        parent: None,
        icon: String::new(),
        description: String::new(),
    }
}

fn proc_obj(id: &str, x: i32, y: i32, w: i32, h: i32) -> ObjectGeom {
    ObjectGeom {
        ix: 0,
        id: id.to_owned(),
        name: id.to_owned(),
        kind: NodeKind::Process,
        rect: Rect::new(x, y, w, h),
        direction: None,
        requests: vec![],
        results: vec![],
        parent: None,
        icon: String::new(),
        description: String::new(),
    }
}

fn container_obj(
    id: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dir: ContainerDirection,
    entries: Vec<(&str, &str)>,
) -> ObjectGeom {
    ObjectGeom {
        ix: 0,
        id: id.to_owned(),
        name: id.to_owned(),
        kind: NodeKind::Container,
        rect: Rect::new(x, y, w, h),
        direction: Some(dir),
        requests: entries
            .iter()
            .filter(|(_, d)| *d == "req")
            .map(|(name, _)| EntryGeom {
                ix: 0,
                name: (*name).to_owned(),
                title: (*name).to_owned(),
                value: MetricValue::Null,
                supplied: MetricValue::Null,
                unit: String::new(),
                description: String::new(),
            })
            .collect(),
        results: entries
            .iter()
            .filter(|(_, d)| *d == "res")
            .map(|(name, _)| EntryGeom {
                ix: 0,
                name: (*name).to_owned(),
                title: (*name).to_owned(),
                value: MetricValue::Null,
                supplied: MetricValue::Null,
                unit: String::new(),
                description: String::new(),
            })
            .collect(),
        parent: None,
        icon: String::new(),
        description: String::new(),
    }
}

fn metric_obj(id: &str, x: i32, y: i32, w: i32, h: i32, dir: ContainerDirection) -> ObjectGeom {
    ObjectGeom {
        ix: 0,
        id: id.to_owned(),
        name: id.to_owned(),
        kind: NodeKind::Metric,
        rect: Rect::new(x, y, w, h),
        direction: Some(dir),
        requests: vec![],
        results: vec![],
        parent: None,
        icon: String::new(),
        description: String::new(),
    }
}

#[test]
fn object_drop_department_on_free_cell_moves() {
    let geometry = Geometry {
        rev: 1,
        objects: vec![dept_obj("d", 0, 0, 4, 4)],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "d".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (4, 4),
        dragged_dir: None,
    });
    assert_eq!(result.commands.len(), 1);
    match &result.commands[0] {
        Command::MoveObject { object, at } => {
            assert_eq!(object, "d");
            assert_eq!(*at, [10, 10]);
        }
        other => panic!("expected MoveObject, got {:?}", other),
    }
}

#[test]
fn object_drop_department_on_department_reparents() {
    let geometry = Geometry {
        rev: 1,
        objects: vec![dept_obj("d1", 0, 0, 4, 4), dept_obj("d2", 10, 10, 4, 4)],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "d1".to_owned(),
        start_cell: (0, 0),
        drop_cell: (12, 12),
        over_dept: Some("d2".to_owned()),
        dragged_size: (4, 4),
        dragged_dir: None,
    });
    assert_eq!(result.commands.len(), 2);
    assert!(result.reparent_dept.is_some());
    assert_eq!(result.reparent_dept.as_deref(), Some("d2"));
    match &result.commands[0] {
        Command::SetObjectParent { object, parent } => {
            assert_eq!(object, "d1");
            assert_eq!(parent.as_deref(), Some("d2"));
        }
        other => panic!("expected SetObjectParent, got {:?}", other),
    }
    match &result.commands[1] {
        Command::MoveObject { object, at } => {
            assert_eq!(object, "d1");
            assert_eq!(*at, [12, 12]);
        }
        other => panic!("expected MoveObject, got {:?}", other),
    }
}

#[test]
fn object_drop_process_on_free_cell_moves() {
    let geometry = Geometry {
        rev: 1,
        objects: vec![proc_obj("p", 0, 0, 2, 2)],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "p".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    assert_eq!(result.commands.len(), 1);
    match &result.commands[0] {
        Command::MoveObject { object, at } => {
            assert_eq!(object, "p");
            assert_eq!(*at, [10, 10]);
        }
        other => panic!("expected MoveObject, got {:?}", other),
    }
}

#[test]
fn object_drop_process_on_department_reparents() {
    let geometry = Geometry {
        rev: 1,
        objects: vec![proc_obj("p", 0, 0, 2, 2), dept_obj("d", 10, 10, 10, 10)],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "p".to_owned(),
        start_cell: (0, 0),
        drop_cell: (12, 12),
        over_dept: Some("d".to_owned()),
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    assert_eq!(result.commands.len(), 2);
    assert_eq!(result.reparent_dept.as_deref(), Some("d"));
    match &result.commands[0] {
        Command::SetObjectParent { object, parent } => {
            assert_eq!(object, "p");
            assert_eq!(parent.as_deref(), Some("d"));
        }
        other => panic!("expected SetObjectParent, got {:?}", other),
    }
}

#[test]
fn object_drop_container_empty_on_free_cell_cancels() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![container_obj(
            "c",
            0,
            0,
            2,
            2,
            ContainerDirection::Request,
            vec![],
        )],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "c".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    assert!(result.commands.is_empty());
}

#[test]
fn object_drop_container_request_on_free_cell_creates_process_and_copies_metrics() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![container_obj(
            "c",
            0,
            0,
            2,
            2,
            ContainerDirection::Request,
            vec![("m1", "req"), ("m2", "req")],
        )],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "c".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    // AddObject(Process) + 2x (AddMetricEntry + Connect) = 5 commands
    assert_eq!(result.commands.len(), 5);
    let process_id = new_process_id(&result.commands, &["c"]);
    match &result.commands[0] {
        Command::AddObject { at, .. } => assert_eq!(*at, Some([10, 10])),
        other => panic!("expected AddObject, got {:?}", other),
    }
    // First metric entry: AddMetricEntry to process container (Result dir)
    match &result.commands[1] {
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            assert_eq!(object, &process_id);
            assert_eq!(*dir, Direction::Result);
            assert_eq!(name, "m1");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }
    // First metric link: Connect from the target result to the dragged request.
    match &result.commands[2] {
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } => {
            assert_eq!(from_object, &process_id);
            assert_eq!(from_entry, "m1");
            assert_eq!(to_object, "c");
            assert_eq!(to_entry, "m1");
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn object_drop_container_request_on_department_creates_process_and_reparents_dept() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            container_obj(
                "c",
                0,
                0,
                2,
                2,
                ContainerDirection::Request,
                vec![("m1", "req")],
            ),
            dept_obj("d", 10, 10, 10, 10),
        ],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "c".to_owned(),
        start_cell: (0, 0),
        drop_cell: (12, 12),
        over_dept: Some("d".to_owned()),
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    assert_eq!(result.commands.len(), 3);
    assert_eq!(result.reparent_dept.as_deref(), Some("d"));
    let process_id = new_process_id(&result.commands, &["c", "d"]);
    assert!(matches!(
        &result.commands[0],
        Command::AddObject {
            at: Some([12, 12]),
            ..
        }
    ));
    // Новый процесс ложится внутрь отдела, а не отдел внутрь процесса.
    match &result.commands[0] {
        Command::AddObject { id, parent, .. } => {
            assert_eq!(id.as_deref(), Some(process_id.as_str()));
            assert_eq!(parent.as_deref(), Some("d"));
        }
        other => panic!("expected AddObject, got {:?}", other),
    }
}

#[test]
fn object_drop_container_on_occupied_non_dept_cancels() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            container_obj("c", 0, 0, 2, 2, ContainerDirection::Request, vec![]),
            proc_obj("p", 10, 10, 2, 2),
        ],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "c".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    assert!(result.commands.is_empty());
}

#[test]
fn object_drop_metric_request_on_free_cell_creates_process_and_metric() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![metric_obj("m", 0, 0, 2, 2, ContainerDirection::Request)],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "m".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    // AddObject(Process) + AddMetricEntry + Connect = 3 commands
    assert_eq!(result.commands.len(), 3);
    let process_id = new_process_id(&result.commands, &["m"]);
    match &result.commands[1] {
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            assert_eq!(object, &process_id);
            assert_eq!(*dir, Direction::Result);
            assert_eq!(name, "m");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }
    match &result.commands[2] {
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } => {
            assert_eq!(from_object, &process_id);
            assert_eq!(from_entry, "m");
            assert_eq!(to_object, "m");
            assert_eq!(to_entry, "m");
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn object_drop_metric_request_on_department_creates_process_and_reparents() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            metric_obj("m", 0, 0, 2, 2, ContainerDirection::Request),
            dept_obj("d", 10, 10, 10, 10),
        ],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "m".to_owned(),
        start_cell: (0, 0),
        drop_cell: (12, 12),
        over_dept: Some("d".to_owned()),
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    assert_eq!(result.commands.len(), 3);
    assert_eq!(result.reparent_dept.as_deref(), Some("d"));
    let process_id = new_process_id(&result.commands, &["m", "d"]);
    // Новый процесс ложится внутрь отдела, а не отдел внутрь процесса.
    match &result.commands[0] {
        Command::AddObject { id, parent, .. } => {
            assert_eq!(id.as_deref(), Some(process_id.as_str()));
            assert_eq!(parent.as_deref(), Some("d"));
        }
        other => panic!("expected AddObject, got {:?}", other),
    }
}

#[test]
fn object_drop_container_request_on_process_copies_metrics() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            container_obj(
                "c",
                0,
                0,
                2,
                2,
                ContainerDirection::Request,
                vec![("m1", "req")],
            ),
            proc_obj("p", 10, 10, 2, 2),
        ],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "c".to_owned(),
        start_cell: (0, 0),
        drop_cell: (11, 11), // inside process rect
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    // Copy metrics: AddMetricEntry + Connect = 2 commands (no new process)
    assert_eq!(result.commands.len(), 2);
    match &result.commands[0] {
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            assert_eq!(object, "p");
            assert_eq!(*dir, Direction::Result);
            assert_eq!(name, "m1");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }
    match &result.commands[1] {
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } => {
            assert_eq!(from_object, "p");
            assert_eq!(from_entry, "m1");
            assert_eq!(to_object, "c");
            assert_eq!(to_entry, "m1");
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn object_drop_container_reuses_matching_target_entry_without_overwriting_it() {
    let source = container_obj(
        "source",
        0,
        0,
        2,
        2,
        ContainerDirection::Request,
        vec![("shared", "req")],
    );
    let mut target = proc_obj("target", 10, 10, 2, 2);
    target.results.push(EntryGeom {
        ix: 42,
        name: "shared".to_owned(),
        title: "shared".to_owned(),
        value: MetricValue::Number(12.0),
        supplied: MetricValue::Number(7.0),
        unit: "кг".to_owned(),
        description: String::new(),
    });
    let ctx = ObjectDropContext {
        geometry: geometry_with(vec![source, target]),
        dragged_id: "source".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    };

    let result = polygram_core::drag_domain::compute_object_drop_commands(&ctx);
    assert_eq!(result.commands.len(), 1);
    assert!(matches!(
        &result.commands[0],
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } if from_object == "target"
            && from_entry == "shared"
            && to_object == "source"
            && to_entry == "shared"
    ));
}

#[test]
fn object_drop_result_container_connects_to_target_request() {
    let source = container_obj(
        "source",
        0,
        0,
        2,
        2,
        ContainerDirection::Result,
        vec![("shared", "res")],
    );
    let mut target = proc_obj("target", 10, 10, 2, 2);
    target.requests.push(EntryGeom {
        ix: 8,
        name: "shared".to_owned(),
        title: "shared".to_owned(),
        value: MetricValue::Null,
        supplied: MetricValue::Null,
        unit: String::new(),
        description: String::new(),
    });
    let ctx = ObjectDropContext {
        geometry: geometry_with(vec![source, target]),
        dragged_id: "source".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    };

    let result = polygram_core::drag_domain::compute_object_drop_commands(&ctx);
    assert_eq!(result.commands.len(), 1);
    assert!(matches!(
        &result.commands[0],
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } if from_object == "source"
            && from_entry == "shared"
            && to_object == "target"
            && to_entry == "shared"
    ));
}

#[test]
fn object_drop_skips_a_connection_that_already_exists() {
    let mut geometry = geometry_with(vec![
        container_obj(
            "source",
            0,
            0,
            2,
            2,
            ContainerDirection::Request,
            vec![("shared", "req")],
        ),
        {
            let mut target = proc_obj("target", 10, 10, 2, 2);
            target.results.push(EntryGeom {
                ix: 42,
                name: "shared".to_owned(),
                title: "shared".to_owned(),
                value: MetricValue::Null,
                supplied: MetricValue::Null,
                unit: String::new(),
                description: String::new(),
            });
            target
        },
    ]);
    geometry.edges.push(EdgeGeom {
        ix: 0,
        from: 42,
        to: 0,
    });
    let ctx = ObjectDropContext {
        geometry,
        dragged_id: "source".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    };

    let result = polygram_core::drag_domain::compute_object_drop_commands(&ctx);
    assert!(result.commands.is_empty());
}

#[test]
fn object_drop_uses_explicit_process_target_even_when_another_object_overlaps() {
    let ctx = ObjectDropContext {
        geometry: geometry_with(vec![
            container_obj(
                "source",
                0,
                0,
                2,
                2,
                ContainerDirection::Request,
                vec![("metric", "req")],
            ),
            proc_obj("target", 10, 10, 2, 2),
            metric_obj("overlap", 10, 10, 2, 2, ContainerDirection::Result),
        ]),
        dragged_id: "source".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    };

    let result = compute_object_drop_commands_with_target(&ctx, Some("target"));
    assert_eq!(result.commands.len(), 2);
    assert!(matches!(
        &result.commands[0],
        Command::AddMetricEntry { object, dir: Direction::Result, .. } if object == "target"
    ));
}

#[test]
fn engine_allows_more_than_eight_metrics_on_one_side() {
    let mut engine = Engine::new();
    engine
        .apply(
            Scope::Root,
            Command::AddObject {
                id: Some("process".to_owned()),
                name: "process".to_owned(),
                kind: NodeKind::Process,
                at: None,
                parent: None,
                direction: None,
                author: None,
                icon: None,
                description: None,
            },
        )
        .unwrap();

    for index in 0..10 {
        engine
            .apply(
                Scope::Root,
                Command::AddMetricEntry {
                    object: "process".to_owned(),
                    dir: Direction::Request,
                    id: Some(format!("request-{index}")),
                    metric_def: "по умолчанию".to_owned(),
                    name: format!("Показатель {index}"),
                    value: MetricValue::Null,
                    required: MetricValue::Null,
                    max: None,
                    fact: MetricValue::Null,
                },
            )
            .unwrap();
    }

    let geometry = engine.geometry();
    let process = geometry
        .objects
        .iter()
        .find(|object| object.id == "process")
        .unwrap();
    assert_eq!(process.requests.len(), 10);
}

#[test]
fn object_drop_container_on_occupied_container_cancels() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            container_obj("c", 0, 0, 2, 2, ContainerDirection::Request, vec![]),
            container_obj("c2", 10, 10, 2, 2, ContainerDirection::Result, vec![]),
        ],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "c".to_owned(),
        start_cell: (0, 0),
        drop_cell: (11, 11),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    assert!(result.commands.is_empty());
}

#[test]
fn object_drop_same_cell_cancels() {
    let geometry = Geometry {
        rev: 1,
        objects: vec![dept_obj("d", 0, 0, 4, 4)],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "d".to_owned(),
        start_cell: (0, 0),
        drop_cell: (0, 0),
        over_dept: None,
        dragged_size: (4, 4),
        dragged_dir: None,
    });
    assert!(result.commands.is_empty());
}

#[test]
fn object_drop_metric_result_on_free_cell_creates_process_and_metric() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![metric_obj("m", 0, 0, 2, 2, ContainerDirection::Result)],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "m".to_owned(),
        start_cell: (0, 0),
        drop_cell: (10, 10),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    // AddObject(Process) + AddMetricEntry + Connect = 3 commands
    assert_eq!(result.commands.len(), 3);
    let process_id = new_process_id(&result.commands, &["m"]);
    match &result.commands[1] {
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            assert_eq!(object, &process_id);
            assert_eq!(*dir, Direction::Request); // источник Result -> цель Request
            assert_eq!(name, "m");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }
    match &result.commands[2] {
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } => {
            assert_eq!(from_object, "m");
            assert_eq!(from_entry, "m");
            assert_eq!(to_object, &process_id);
            assert_eq!(to_entry, "m");
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn object_drop_metric_on_metric_connects_only() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            metric_obj("m", 0, 0, 2, 2, ContainerDirection::Request),
            metric_obj("m2", 10, 10, 2, 2, ContainerDirection::Result),
        ],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "m".to_owned(),
        start_cell: (0, 0),
        drop_cell: (11, 11),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    // Цель — показатель: только связь, запись не создаётся
    assert_eq!(result.commands.len(), 1);
    match &result.commands[0] {
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } => {
            assert_eq!(from_object, "m2");
            assert_eq!(from_entry, "m");
            assert_eq!(to_object, "m");
            assert_eq!(to_entry, "m");
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn object_drop_metric_request_on_process_adds_entry_and_connects() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            metric_obj("m", 0, 0, 2, 2, ContainerDirection::Request),
            proc_obj("p", 10, 10, 2, 2),
        ],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "m".to_owned(),
        start_cell: (0, 0),
        drop_cell: (11, 11),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    // AddMetricEntry + Connect = 2 команды (процесс уже есть)
    assert_eq!(result.commands.len(), 2);
    match &result.commands[0] {
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            assert_eq!(object, "p");
            assert_eq!(*dir, Direction::Result);
            assert_eq!(name, "m");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }
    match &result.commands[1] {
        Command::Connect {
            from_object,
            to_object,
            ..
        } => {
            assert_eq!(from_object, "p");
            assert_eq!(to_object, "m");
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn object_drop_metric_request_on_container_matching_direction() {
    use polygram_core::types::ContainerDirection;
    // Источник Запрос -> целевой контейнер Результат (направления противоположны)
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            metric_obj("m", 0, 0, 2, 2, ContainerDirection::Request),
            container_obj("c", 10, 10, 2, 2, ContainerDirection::Result, vec![]),
        ],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "m".to_owned(),
        start_cell: (0, 0),
        drop_cell: (11, 11),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    assert_eq!(result.commands.len(), 2);
    match &result.commands[0] {
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            assert_eq!(object, "c");
            assert_eq!(*dir, Direction::Result);
            assert_eq!(name, "m");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }
    match &result.commands[1] {
        Command::Connect {
            from_object,
            to_object,
            ..
        } => {
            assert_eq!(from_object, "c");
            assert_eq!(to_object, "m");
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn object_drop_metric_request_on_container_mismatching_direction_cancels() {
    use polygram_core::types::ContainerDirection;
    // Источник Запрос -> цель Результат, а контейнер Запрос -> отмена
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            metric_obj("m", 0, 0, 2, 2, ContainerDirection::Request),
            container_obj("c", 10, 10, 2, 2, ContainerDirection::Request, vec![]),
        ],
        edges: vec![],
    };
    let result = polygram_core::drag_domain::compute_object_drop_commands(&ObjectDropContext {
        geometry,
        dragged_id: "m".to_owned(),
        start_cell: (0, 0),
        drop_cell: (11, 11),
        over_dept: None,
        dragged_size: (2, 2),
        dragged_dir: None,
    });
    assert!(result.commands.is_empty());
}

#[test]
fn object_drop_metric_request_on_free_cell_connects_result_to_request() {
    use polygram_core::types::ContainerDirection;
    // Источник Запрос -> цель создаётся с Результатом, связь идёт от Результата к Запросу.
    let geometry = Geometry {
        rev: 1,
        objects: vec![metric_obj("m", 0, 0, 2, 2, ContainerDirection::Request)],
        edges: vec![],
    };
    let result = compute_metric_drop_object(
        &geometry,
        "m",
        "m",
        ContainerDirection::Request,
        (0, 0),
        (10, 10),
        None,
        (2, 2),
        None,
    );
    assert_eq!(result.commands.len(), 3);
    let process_id = new_process_id(&result.commands, &["m"]);
    match &result.commands[1] {
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            assert_eq!(object, &process_id);
            assert_eq!(*dir, Direction::Result);
            assert_eq!(name, "m");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }
    match &result.commands[2] {
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } => {
            assert_eq!(from_object, &process_id);
            assert_eq!(from_entry, "m");
            assert_eq!(to_object, "m");
            assert_eq!(to_entry, "m");
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn object_drop_metric_result_on_free_cell_connects_source_to_request() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![metric_obj("m", 0, 0, 2, 2, ContainerDirection::Result)],
        edges: vec![],
    };
    let result = compute_metric_drop_object(
        &geometry,
        "m",
        "m",
        ContainerDirection::Result,
        (0, 0),
        (10, 10),
        None,
        (2, 2),
        None,
    );
    assert_eq!(result.commands.len(), 3);
    let process_id = new_process_id(&result.commands, &["m"]);
    match &result.commands[2] {
        Command::Connect {
            from_object,
            to_object,
            ..
        } => {
            assert_eq!(from_object, "m");
            assert_eq!(to_object, &process_id);
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

#[test]
fn object_drop_metric_request_on_department_connects_result_to_request() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            metric_obj("m", 0, 0, 2, 2, ContainerDirection::Request),
            dept_obj("d", 10, 10, 10, 10),
        ],
        edges: vec![],
    };
    let result = compute_metric_drop_object(
        &geometry,
        "m",
        "m",
        ContainerDirection::Request,
        (0, 0),
        (12, 12),
        Some("d"),
        (2, 2),
        None,
    );
    assert_eq!(result.commands.len(), 3);
    assert_eq!(result.reparent_dept.as_deref(), Some("d"));
    let process_id = new_process_id(&result.commands, &["m", "d"]);
    // Новый процесс ложится внутрь отдела, а не отдел внутрь процесса.
    match &result.commands[0] {
        Command::AddObject { id, parent, .. } => {
            assert_eq!(id.as_deref(), Some(process_id.as_str()));
            assert_eq!(parent.as_deref(), Some("d"));
        }
        other => panic!("expected AddObject, got {:?}", other),
    }
    match &result.commands[1] {
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            assert_eq!(object, &process_id);
            assert_eq!(*dir, Direction::Result);
            assert_eq!(name, "m");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }
}

#[test]
fn object_drop_metric_request_on_process_connects_result_to_request() {
    use polygram_core::types::ContainerDirection;
    let geometry = Geometry {
        rev: 1,
        objects: vec![
            metric_obj("m", 0, 0, 2, 2, ContainerDirection::Request),
            proc_obj("p", 10, 10, 2, 2),
        ],
        edges: vec![],
    };
    let target = &geometry.objects[1];
    let result = compute_metric_drop_object(
        &geometry,
        "m",
        "m",
        ContainerDirection::Request,
        (0, 0),
        (11, 11),
        None,
        (2, 2),
        Some(target),
    );
    assert_eq!(result.commands.len(), 2);
    match &result.commands[0] {
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            assert_eq!(object, "p");
            assert_eq!(*dir, Direction::Result);
            assert_eq!(name, "m");
        }
        other => panic!("expected AddMetricEntry, got {:?}", other),
    }
    match &result.commands[1] {
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } => {
            assert_eq!(from_object, "p");
            assert_eq!(from_entry, "m");
            assert_eq!(to_object, "m");
            assert_eq!(to_entry, "m");
        }
        other => panic!("expected Connect, got {:?}", other),
    }
}

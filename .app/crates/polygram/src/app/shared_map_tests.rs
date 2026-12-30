use super::*;
use crate::app::sidebar::state::MessageRole;
use crate::app::test_support::test_app;
use polygram_core::{Direction, MetricValue, NodeKind};

fn object(id: &str, name: &str) -> Command {
    let id = Some(id.to_owned());
    Command::AddObject {
        id,
        name: name.to_owned(),
        kind: NodeKind::Process,
        author: None,
        at: None,
        parent: None,
        icon: None,
        description: None,
        direction: None,
    }
}

fn rename(id: &str, name: &str) -> Command {
    Command::RenameObject {
        object: id.to_owned(),
        name: name.to_owned(),
    }
}

fn say(app: &mut PolygramApp, id: &str, text: &str) {
    app.sidebar.append_message_once(
        id,
        MessageRole::User,
        text.to_owned(),
        format!("event-{text}"),
    );
}

fn names(app: &PolygramApp) -> Vec<String> {
    let mut names: Vec<String> = app
        .canvas
        .objects
        .iter()
        .map(|object| object.name.clone())
        .collect();
    names.sort();
    names
}

fn texts(app: &PolygramApp, id: &str) -> Vec<String> {
    app.sidebar.chats[id]
        .iter()
        .map(|message| message.text.clone())
        .collect()
}

/// Две карты, у которых есть общая версия.
fn pair(name: &str) -> (PolygramApp, PolygramApp, Doc, [std::path::PathBuf; 2]) {
    let (mut one, first) = test_app(&format!("{name}_one"));
    let (mut two, second) = test_app(&format!("{name}_two"));
    one.apply_cmd(object("001", "Рубка"));
    say(&mut one, "001", "Привет");
    let base = capture_on(&one, "НОУТБУК");
    let changes = difference(&capture_on(&two, "СЕРВЕР"), &base);
    apply_on(&mut two, changes, "СЕРВЕР").unwrap();
    (one, two, base, [first, second])
}

fn finish(apps: (PolygramApp, PolygramApp), directories: [std::path::PathBuf; 2]) {
    drop(apps);
    directories
        .iter()
        .for_each(|directory| std::fs::remove_dir_all(directory).unwrap());
}

#[test]
fn the_other_computer_shows_exactly_the_same_map() {
    let (mut one, mut two, base, directories) = pair("shared_same");
    // Дробные числа не теряют последний знак: иначе карты бесконечно «отличались» бы.
    one.apply_cmd(Command::AddMetricDef {
        id: Some("d".to_owned()),
        name: "Доля".to_owned(),
        kind: Default::default(),
        unit: String::new(),
        api: None,
    });
    let value = MetricValue::Number(0.1 + 0.2);
    one.apply_cmd(Command::AddMetricEntry {
        object: "001".to_owned(),
        dir: Direction::Result,
        id: Some("e".to_owned()),
        metric_def: "d".to_owned(),
        name: "Доля".to_owned(),
        value,
        required: MetricValue::Null,
        max: None,
        fact: MetricValue::Null,
    });
    let next = capture_on(&one, "НОУТБУК");
    let sent: Doc =
        serde_json::from_str(&serde_json::to_string(&difference(&base, &next)).unwrap()).unwrap();
    apply_on(&mut two, sent, "СЕРВЕР").unwrap();
    assert_eq!(capture_on(&two, "СЕРВЕР"), next);
    assert_eq!(names(&two), names(&one));
    assert_eq!(texts(&two, "001"), ["Привет"]);
    finish((one, two), directories);
}

#[test]
fn edits_made_apart_are_joined() {
    let (mut one, mut two, base, directories) = pair("shared_join");
    one.apply_cmd(rename("001", "Рубка леса"));
    one.apply_cmd(object("777", "С ноутбука"));
    say(&mut one, "777", "Чат ноутбука");
    say(&mut one, "001", "С ноутбука");
    // На другом компьютере случайно выпал тот же номер.
    two.apply_cmd(object("777", "С сервера"));
    say(&mut two, "001", "С сервера");
    let (mine, theirs) = (capture_on(&one, "НОУТБУК"), capture_on(&two, "СЕРВЕР"));
    let merged = merge(&base, mine.clone(), &difference(&base, &theirs));
    apply_on(&mut one, difference(&mine, &merged), "НОУТБУК").unwrap();
    assert_eq!(names(&one), ["Рубка леса", "С ноутбука", "С сервера"]);
    assert_eq!(texts(&one, "001"), ["Привет", "С сервера", "С ноутбука"]);
    let moved = one
        .canvas
        .objects
        .iter()
        .find(|object| object.name == "С ноутбука")
        .unwrap()
        .id
        .clone();
    assert_ne!(moved, "777");
    assert_eq!(texts(&one, &moved), ["Чат ноутбука"]);

    apply_on(
        &mut two,
        difference(&theirs, &capture_on(&one, "НОУТБУК")),
        "СЕРВЕР",
    )
    .unwrap();
    assert_eq!(capture_on(&two, "СЕРВЕР"), capture_on(&one, "НОУТБУК"));
    finish((one, two), directories);
}

#[test]
fn an_edit_that_already_arrived_is_not_repeated() {
    let (mut one, two, base, directories) = pair("shared_repeat");
    one.apply_cmd(object("002", "Новый"));
    say(&mut one, "001", "Ещё");
    let mine = capture_on(&one, "НОУТБУК");
    // Сервер принял правку, но его ответ потерялся.
    assert_eq!(merge(&base, mine.clone(), &difference(&base, &mine)), mine);
    let mut later = mine.clone();
    later
        .get_mut(COMMANDS)
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(value(&rename("002", "Переименован")));
    let merged = merge(&base, mine.clone(), &difference(&base, &later));
    assert_eq!(merged, later);
    finish((one, two), directories);
}

#[test]
fn a_deleted_object_does_not_break_the_edits_of_the_other_computer() {
    let (mut one, mut two, base, directories) = pair("shared_delete");
    one.apply_cmd(rename("001", "Поздно"));
    one.apply_cmd(object("003", "Остаётся"));
    two.apply_cmd(Command::RemoveObject {
        object: "001".to_owned(),
    });
    let mine = capture_on(&one, "НОУТБУК");
    let merged = merge(
        &base,
        mine.clone(),
        &difference(&base, &capture_on(&two, "СЕРВЕР")),
    );
    apply_on(&mut one, difference(&mine, &merged), "НОУТБУК").unwrap();
    assert_eq!(names(&one), ["Остаётся"]);
    finish((one, two), directories);
}

#[test]
fn folders_runs_and_sessions_stay_with_their_computer() {
    let (mut one, mut two, _, directories) = pair("shared_own");
    let mut config = one.sidebar.node_config("001");
    config.claude.enabled = true;
    config.claude.folder = "C:\\Ноутбук".to_owned();
    one.sidebar.set_node_config("001", config.clone());
    let id = one.sidebar.sessions["001"][0].id.clone();
    let here = crate::app::claude::ClaudeStep {
        session: "s".to_owned(),
        folder: "C:\\Ноутбук".to_owned(),
        message: "m".to_owned(),
        total: Default::default(),
    };
    one.sidebar.set_claude_step("001", &id, here);
    let step = |app: &PolygramApp| app.sidebar.sessions["001"][0].claude.clone().unwrap();
    let doc = capture_on(&one, "НОУТБУК");
    let changes = difference(&capture_on(&two, "СЕРВЕР"), &doc);
    apply_on(&mut two, changes, "СЕРВЕР").unwrap();
    let theirs = two.sidebar.node_config("001").claude;
    assert!(theirs.enabled && theirs.folder.is_empty());
    assert_eq!(step(&two).folder, "компьютер НОУТБУК:C:\\Ноутбук");
    // Вернувшись домой, шаг снова продолжается.
    apply_on(&mut one, doc, "НОУТБУК").unwrap();
    assert_eq!(one.sidebar.node_config("001"), config);
    assert_eq!(step(&one).folder, "C:\\Ноутбук");

    // Перезапуск сервера не обрывает сессию, которая идёт на ноутбуке.
    let sessions = two.sidebar.sessions.get_mut("001").unwrap();
    sessions[0].status = crate::app::sidebar::sessions::SessionStatus::Running;
    assert_eq!(sessions[0].device, "НОУТБУК");
    assert!(!two.sidebar.interrupt_running_sessions(&[]));
    finish((one, two), directories);
}

#[test]
fn a_damaged_section_changes_nothing() {
    let (one, mut two, _, directories) = pair("shared_damaged");
    let before = capture_on(&two, "СЕРВЕР");
    let changes = Doc::from([
        (PROFILE.to_owned(), json!({ "user_name": "Другое" })),
        ("chat/001".to_owned(), json!("мусор")),
    ]);
    assert!(apply_on(&mut two, changes, "СЕРВЕР").is_err());
    assert_eq!(capture_on(&two, "СЕРВЕР"), before);
    finish((one, two), directories);
}

#[test]
fn fields_changed_on_both_sides_are_joined_and_the_sender_wins() {
    let base = json!({ "a": 1, "b": 1, "list": [{ "id": "1", "x": 1 }, { "id": "2", "x": 1 }], "value": { "Number": 1 } });
    let mine = json!({ "a": 2, "b": 1, "list": [{ "id": "1", "x": 2 }], "value": { "Number": 2 } });
    let theirs = json!({ "a": 3, "b": 3, "list": [{ "id": "1", "x": 1 }, { "id": "2", "x": 1 }, { "id": "3" }], "value": { "Text": "x" } });
    let merged = merge_value(&base, &mine, &theirs);
    assert_eq!(
        merged,
        json!({ "a": 2, "b": 3, "list": [{ "id": "1", "x": 2 }, { "id": "3" }], "value": { "Number": 2 } })
    );
}

#[test]
fn both_computers_see_who_changed_what() {
    let (mut one, mut two, base, directories) = pair("shared_history");
    one.history.skip_to(one.engine.command_journal().len());
    one.apply_cmd(rename("001", "Рубка леса"));
    one.record("Агент «Рубка»", "");
    let changes = difference(&base, &capture_on(&one, "НОУТБУК"));
    let before = two.history.entries().len();
    apply_on(&mut two, changes, "СЕРВЕР").unwrap();
    two.record_user();
    assert_eq!(
        two.history.entries().len(),
        before + 1,
        "чужая правка не записана второй раз от имени человека"
    );
    let last = two.history.entries().last().unwrap().clone();
    assert_eq!(
        (last.who.as_str(), last.what.as_str()),
        ("Агент «Рубка»", "Название: «Рубка» → «Рубка леса»")
    );
    two.return_change(&last.id).unwrap();
    assert_eq!(names(&two), ["Рубка"]);
    finish((one, two), directories);
}

/// Задач больше нет: прежний раздел пропускается, а общая карта от него освобождается.
#[test]
fn tasks_of_an_older_version_leave_the_shared_map() {
    let (one, mut two, base, directories) = pair("shared_tasks");
    let todo = (
        "todo/001".to_owned(),
        json!([{ "id": "todo_1", "title": "Старое", "done": false }]),
    );
    apply_on(&mut two, Doc::from([todo.clone()]), "СЕРВЕР").unwrap();
    assert!(!capture_on(&two, "СЕРВЕР").contains_key("todo/001"));
    let mut old = base;
    old.extend([todo]);
    assert_eq!(
        difference(&old, &capture_on(&one, "НОУТБУК"))["todo/001"],
        Value::Null
    );
    finish((one, two), directories);
}

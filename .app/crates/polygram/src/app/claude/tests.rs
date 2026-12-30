use serde_json::json;

use super::run::{arguments, parse, Event};
use super::*;
use crate::app::sidebar::state::{Grant, MessageRole, NodeAgentConfig, NodeEntityKind};
use crate::app::test_support::test_app;
use polygram_core::{Command, NodeKind};

fn app_with_claude(name: &str, access: ClaudeAccess) -> (PolygramApp, std::path::PathBuf) {
    let (mut app, directory) = test_app(name);
    app.apply_cmd(Command::AddObject {
        id: Some("205".to_owned()),
        name: "Разработка".to_owned(),
        kind: NodeKind::Process,
        author: None,
        at: Some([10, 10]),
        parent: None,
        direction: None,
        icon: None,
        description: None,
    });
    app.sidebar.set_node_config(
        "205",
        NodeAgentConfig {
            entity: NodeEntityKind::Agent,
            claude: ClaudeLink {
                enabled: true,
                folder: directory.to_string_lossy().into_owned(),
                access,
                ..Default::default()
            },
            ..Default::default()
        },
    );
    (app, directory)
}

fn request(app: &PolygramApp, access: ClaudeAccess) -> Request {
    Request {
        request_id: "request".to_owned(),
        target_id: "205".to_owned(),
        chat_session: String::new(),
        event_id: String::new(),
        prompt: "Сделай".to_owned(),
        codex: false,
        system: "Контекст".to_owned(),
        folder: app.sidebar.node_config("205").claude.folder,
        from_user: true,
        access,
        map: true,
        server: false,
        hop: 1,
        started: false,
        again: false,
        autopilot: false,
        allowed: Vec::new(),
        connections: Vec::new(),
        skills_off: Vec::new(),
        written: Vec::new(),
        attached: Vec::new(),
        meeting: false,
        decision: None,
        budget: None,
        before: None,
        own_folder: String::new(),
        alone: false,
    }
}

#[test]
fn stream_gives_activity_answer_and_branch_point() {
    let line = json!({
        "type": "assistant", "uuid": "m1", "parent_tool_use_id": null,
        "message": {"content": [{"type": "text", "text": "Читаю"}, {"type": "tool_use", "name": "Read"}]}
    });
    assert_eq!(
        parse(&line.to_string()),
        [
            Event::Message("m1".to_owned()),
            Event::Activity("читает файлы".to_owned())
        ]
    );
    let helper = json!({"type": "assistant", "uuid": "m2", "parent_tool_use_id": "t", "message": {"content": []}});
    assert!(parse(&helper.to_string()).is_empty());
    let step = |event| {
        parse(
            &json!({"type": "stream_event", "parent_tool_use_id": null, "event": event})
                .to_string(),
        )
    };
    assert_eq!(
        step(json!({"type": "content_block_start", "content_block": {"type": "text", "text": ""}})),
        [Event::Text {
            fresh: true,
            text: String::new()
        }]
    );
    assert_eq!(
        step(json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Да"}})),
        [Event::Text {
            fresh: false,
            text: "Да".to_owned()
        }]
    );
    assert!(step(
        json!({"type": "content_block_delta", "delta": {"type": "thinking_delta", "thinking": "М"}})
    )
    .is_empty());
    let done = json!({"type": "result", "subtype": "success", "is_error": false, "result": "Да", "session_id": "s"});
    assert_eq!(
        parse(&done.to_string()),
        [Event::Finished {
            result: Ok("Да".to_owned()),
            session: "s".to_owned(),
            asked: None
        }]
    );
    // Такой ответ Claude Code действительно присылает при пустом балансе.
    let unpaid = json!({"type": "result", "subtype": "success", "is_error": true, "result": "Credit balance is too low", "session_id": "s"});
    let events = parse(&unpaid.to_string());
    assert!(
        matches!(&events[0], Event::Finished { result: Err(error), .. } if error.contains(run::CONNECT))
    );
    assert!(parse("не json").is_empty());
}

#[test]
fn command_never_bypasses_permissions_and_keeps_the_agent_in_its_room() {
    let (app, directory) = app_with_claude("claude_arguments", ClaudeAccess::Read);
    for access in ClaudeAccess::ALL {
        let mut request = request(&app, access);
        let arguments = arguments(
            &request,
            &Start::Continue("old".to_owned()),
            Path::new("rules.txt"),
        );
        // Описание узла меняют только слова человека.
        assert!(!arguments
            .iter()
            .any(|argument| argument == "--disallowedTools"));
        assert!(
            !arguments.iter().any(|argument| argument == "--chrome"),
            "браузер включает человек"
        );
        request.connections = vec!["claude-in-chrome".to_owned()];
        let browsing = super::run::arguments(&request, &Start::New, Path::new("rules.txt"));
        assert!(["--chrome", "--strict-mcp-config"]
            .iter()
            .all(|key| browsing.iter().any(|argument| argument == key)));
        request.from_user = false;
        let routed = super::run::arguments(&request, &Start::New, Path::new("rules.txt"));
        assert!(routed
            .windows(2)
            .any(|pair| pair == ["--disallowedTools", "mcp__polygram__set_description"]));
        let alone = super::run::arguments(
            &Request {
                alone: true,
                ..request.clone()
            },
            &Start::New,
            Path::new("rules.txt"),
        );
        assert!(alone.windows(2).any(|pair| pair
            == [
                "--disallowedTools",
                "mcp__polygram__set_description,Task,Agent"
            ]));
        assert!(!arguments
            .iter()
            .any(|argument| argument.contains("bypass") || argument.contains("dangerously")));
        assert!(arguments
            .windows(2)
            .any(|pair| pair == ["--permission-prompts", "none"]));
        assert!(arguments.windows(2).any(|pair| pair == ["--resume", "old"]));
        let tools = if access == ClaudeAccess::Read {
            "mcp__polygram__get_workspace,mcp__polygram__find_notes,mcp__polygram__read_note,mcp__polygram__send_message,mcp__polygram__remember,mcp__polygram__save_skill,mcp__polygram__set_description"
        } else {
            "mcp__polygram"
        };
        assert!(arguments
            .windows(2)
            .any(|pair| pair == ["--allowedTools", tools]));
        assert!(arguments
            .iter()
            .any(|argument| argument.contains(r#""POLYGRAM_AGENT_NODE":"205""#)));
        assert!(arguments
            .iter()
            .any(|argument| argument.contains(r#""built-in-browser":"name-only""#)));
    }
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn answer_returns_to_its_chat_session_with_files_and_branch_point() {
    let (mut app, directory) = app_with_claude("claude_answer", ClaudeAccess::Edit);
    std::fs::write(directory.join("бургер.png"), "").unwrap();
    app.sidebar.append_message_once(
        "205",
        MessageRole::User,
        "Нарисуй бургер".to_owned(),
        "question".to_owned(),
    );
    let chat_session = app.sidebar.session_of_event("205", "question").unwrap();
    app.sidebar.bind_cycle("205", &chat_session, "request");
    let mut request = request(&app, ClaudeAccess::Edit);
    request.chat_session.clone_from(&chat_session);
    let step = ClaudeStep {
        session: "new".to_owned(),
        folder: request.folder.clone(),
        message: "m1".to_owned(),
        total: Usage::default(),
    };
    app.finish_claude(
        &request,
        Ok("Готово: `бургер.png`, а `нет.png` не вышел.".to_owned()),
        Some(step.clone()),
    );

    let answer = app.sidebar.chats["205"].last().unwrap();
    assert_eq!(answer.role, MessageRole::Agent);
    assert_eq!(answer.claude.as_ref(), Some(&step));
    assert!(
        matches!(answer.widgets.as_slice(), [ChatWidget::Image { title, .. }] if title == "бургер.png")
    );
    let session = app.sidebar.session("205", &chat_session).unwrap();
    assert_eq!(session.status, SessionStatus::Done);
    assert_eq!(session.claude.as_ref(), Some(&step));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn work_started_by_an_outside_helper_only_reads() {
    let (mut app, directory) = app_with_claude("claude_access", ClaudeAccess::Auto);
    let target = SidebarTarget::resolve(&app.canvas.objects, Some("205"));
    app.submit_claude(&target, "a", "", "", "Сделай".to_owned(), true, 0)
        .unwrap();
    app.submit_claude(&target, "b", "", "", "Сделай".to_owned(), false, 0)
        .unwrap();
    assert_eq!(app.claude.queue[0].access, ClaudeAccess::Auto);
    assert_eq!(app.claude.queue[1].access, ClaudeAccess::Auto);
    assert!(app.claude.activity("205", &shown(&app)).is_some());
    app.stop_claude("205");
    assert!(app.claude.activity("205", &shown(&app)).is_none());
    app.outside_message = true;
    app.route_node_message(
        "agent-poly",
        None,
        "205",
        "Снаружи".to_owned(),
        Vec::new(),
        0,
        None,
    )
    .unwrap();
    app.route_node_message(
        "agent-poly",
        None,
        "205",
        "Изнутри".to_owned(),
        Vec::new(),
        0,
        None,
    )
    .unwrap();
    assert_eq!(app.claude.queue[0].access, ClaudeAccess::Read);
    assert_eq!(app.claude.queue[1].access, ClaudeAccess::Auto);
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_task_waits_for_the_sleeping_server_or_runs_here_by_choice() {
    let (mut app, directory) = app_with_claude("claude_server_chat", ClaudeAccess::Edit);
    std::fs::write(directory.join("бургер.png"), "").unwrap();
    let here = say(&mut app, "Сделай");
    assert!(!here.server);
    answer(&mut app, &here, "local");
    let mut config = app.sidebar.node_config("205");
    config
        .claude
        .server_folder
        .clone_from(&config.claude.folder);
    app.sidebar.set_node_config("205", config);
    app.claude.sleeping_server_for_tests();

    let request = say(&mut app, "Нарисуй");
    assert!(request.server && !request.map);
    assert!(!arguments(&request, &Start::New, Path::new("rules.txt"))
        .iter()
        .any(|argument| argument == "mcp__polygram"));
    // Даже при одинаковом пути сессию другого компьютера не продолжают.
    assert_eq!(app.claude_start(&request).0, Start::New);
    app.tick_claude();
    assert_eq!(app.claude.queue.len(), 1);
    assert!(
        app.claude.waits_for_server("205", &shown(&app))
            && app
                .claude
                .activity("205", &shown(&app))
                .unwrap()
                .contains("не в сети")
    );
    // Обновлению такая задача не мешает: она сохраняется вместе с картой.
    assert!(!app.claude.working());
    assert_eq!(app.claude.unfinished(), [request.clone()]);

    app.run_waiting_here(Some("другой"));
    assert!(app.claude.queue[0].server);
    app.run_waiting_here(Some("205"));
    let moved = &app.claude.queue[0];
    assert!(!moved.server && moved.map && !app.claude.waits_for_server("205", &shown(&app)));
    assert_eq!(moved.folder, app.sidebar.node_config("205").claude.folder);

    app.finish_claude(&request, Ok("Готово: `бургер.png`".to_owned()), None);
    assert!(app.sidebar.chats["205"].last().unwrap().widgets.is_empty());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn codex_runs_on_the_selected_server() {
    let (mut app, directory) = app_with_claude("codex_server_chat", ClaudeAccess::Edit);
    let mut config = app.sidebar.node_config("205");
    config.claude.executor = super::Executor::Codex;
    config
        .claude
        .server_folder
        .clone_from(&config.claude.folder);
    app.sidebar.set_node_config("205", config.clone());
    app.claude.sleeping_server_for_tests();

    let request = say(&mut app, "Проверь проект");
    assert!(request.codex);
    assert!(request.server);
    assert_eq!(request.folder, config.claude.server_folder);

    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_person_does_not_wait_for_work_the_agents_started_themselves() {
    let (mut app, directory) = app_with_claude("claude_places", ClaudeAccess::Edit);
    let work = |session: &str| Request {
        chat_session: session.to_owned(),
        from_user: false,
        ..request(&app, ClaudeAccess::Read)
    };
    let tasks: Vec<_> = ["a", "b", "c"].map(work).into();
    app.claude.queue = tasks.clone().into();
    // Разные работы одного узла идут рядом, но третье место остаётся человеку.
    assert_eq!(app.next_request(true), Some(0));
    app.claude.runs = tasks[..2].iter().cloned().map(Run::idle).collect();
    app.claude.queue = [tasks[2].clone()].into();
    assert_eq!(app.next_request(true), None);
    let person = say(&mut app, "Привет");
    assert_eq!(app.next_request(true), Some(1));
    // Внутри одной сессии порядок строгий.
    app.claude.runs = vec![Run::idle(person)];
    let more = say(&mut app, "И ещё");
    app.claude.queue = [more].into();
    assert_eq!(app.next_request(true), None);
    app.claude.runs.clear();
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn interrupted_work_continues_once_in_its_own_session() {
    let (mut app, directory) = app_with_claude("claude_interrupted", ClaudeAccess::Edit);
    let request = say(&mut app, "Сделай");
    app.claude.queue.clear();
    let step = ClaudeStep {
        session: "s1".to_owned(),
        folder: request.folder.clone(),
        message: String::new(),
        total: Usage::default(),
    };
    app.sidebar
        .set_claude_step("205", &request.chat_session, step);
    app.claude.runs = vec![Run::idle(request.clone())];
    let saved: Vec<Request> =
        serde_json::from_value(serde_json::to_value(app.claude.unfinished()).unwrap()).unwrap();
    app.claude.runs.clear();
    assert!(saved[0].started);

    app.continue_interrupted(saved[0].clone());
    let again = app.claude.queue.pop_front().unwrap();
    assert!(again.again && !again.started);
    assert_eq!(app.claude_start(&again).0, Start::Continue("s1".to_owned()));
    app.continue_interrupted(Request {
        started: true,
        ..again
    });
    assert!(app.claude.queue.is_empty());
    assert!(app.sidebar.chats["205"]
        .last()
        .unwrap()
        .text
        .contains("второй раз"));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn an_important_step_waits_for_the_person_and_continues_from_the_same_place() {
    let (mut app, directory) = app_with_claude("claude_approval", ClaudeAccess::Auto);
    let line = json!({ "type": "result", "subtype": "success", "stop_reason": "tool_deferred", "result": "", "session_id": "s1",
        "deferred_tool_use": { "id": "toolu_1", "name": "Bash", "input": { "command": "git push" } } });
    let Some(Event::Finished {
        asked: Some(step), ..
    }) = parse(&line.to_string()).pop()
    else {
        panic!("step is asked")
    };
    let request = say(&mut app, "Отправь");
    let session = request.chat_session.clone();
    let ask = |app: &mut PolygramApp, request: &Request| {
        app.claude.queue.clear();
        let known = ClaudeStep {
            session: "s1".to_owned(),
            folder: request.folder.clone(),
            message: String::new(),
            total: Usage::default(),
        };
        app.sidebar.set_claude_step("205", &session, known);
        app.ask_person(request, &step);
    };
    ask(&mut app, &request);
    assert_eq!(
        app.sidebar.session("205", &session).unwrap().status,
        SessionStatus::AwaitingHuman
    );
    assert!(app.sidebar.chats["205"]
        .last()
        .unwrap()
        .text
        .contains("git push"));
    // Работа, пришедшая от другого узла, ждёт ответа человека.
    let target = SidebarTarget::resolve(&app.canvas.objects, Some("205"));
    app.submit_claude(
        &target,
        "x",
        &session,
        "",
        "Ответ ребёнка".to_owned(),
        false,
        0,
    )
    .unwrap();
    assert_eq!(app.next_request(true), None);

    // Кнопка переживает перезапуск, а второе нажатие ничего не разрешает.
    let saved = serde_json::to_value(&app.sidebar.sessions).unwrap();
    app.sidebar.sessions = serde_json::from_value(saved).unwrap();
    app.answer_step("205", &session, "toolu_1", true, Grant::Once)
        .unwrap();
    assert!(app
        .answer_step("205", &session, "toolu_1", true, Grant::Once)
        .is_err());
    assert_eq!(app.next_request(true), Some(0));
    let allowed = app.claude.queue[0].clone();
    let (start, _) = app.claude_start(&allowed);
    assert_eq!(start, Start::Continue("s1".to_owned()));
    let line = arguments(&allowed, &start, Path::new("rules.txt")).join(" ");
    assert!(
        line.contains(r#""--ask-first","auto","toolu_1","allow""#),
        "{line}"
    );

    // Слова вместо кнопки — отказ с пояснением.
    ask(&mut app, &request);
    app.sidebar.composer = "Сначала тесты".to_owned();
    app.submit_sidebar_text(&target);
    let decision = app.claude.queue[0].decision.clone().unwrap();
    assert!(!decision.allow && decision.words == "Сначала тесты");
    assert!(app
        .sidebar
        .session("205", &session)
        .unwrap()
        .approval
        .is_none());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn similar_steps_are_allowed_by_a_rule_and_everything_by_the_autopilot_window() {
    let (mut app, directory) = app_with_claude("claude_similar", ClaudeAccess::Auto);
    let line = json!({ "type": "result", "subtype": "success", "stop_reason": "tool_deferred", "result": "", "session_id": "s1",
        "deferred_tool_use": { "id": "toolu_1", "name": "Bash", "input": { "command": "git push" } } });
    let Some(Event::Finished {
        asked: Some(step), ..
    }) = parse(&line.to_string()).pop()
    else {
        panic!("step is asked")
    };
    let request = say(&mut app, "Отправь");
    let session = request.chat_session.clone();
    app.claude.queue.clear();
    app.ask_person(&request, &step);
    app.answer_step("205", &session, "toolu_1", true, Grant::Similar)
        .unwrap();
    assert_eq!(app.claude.queue[0].allowed, ["command git push"]);
    app.claude.queue.clear();
    assert_eq!(
        say(&mut app, "Ещё").allowed,
        ["command git push"],
        "правило действует и дальше"
    );

    // «Всё» сначала спрашивает в окне: до подтверждения ничего не разрешено.
    app.claude.queue.clear();
    app.ask_person(&request, &step);
    app.answer_step("205", &session, "toolu_1", true, Grant::All)
        .unwrap();
    assert!(app.claude.queue.is_empty() && !app.sidebar.node_config("205").claude.autopilot);
    assert!(
        app.claude.ask_autopilot.is_some()
            && app
                .sidebar
                .session("205", &session)
                .unwrap()
                .approval
                .is_some()
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn autopilot_skips_questions_and_belongs_to_one_node() {
    let (mut app, directory) = app_with_claude("claude_autopilot", ClaudeAccess::Read);
    app.set_autopilot("205", true);
    let request = say(&mut app, "Сделай");
    let line = arguments(&request, &Start::New, Path::new("rules.txt")).join(" ");
    assert!(
        line.contains("bypassPermissions") && line.contains(r#""--ask-first","autopilot""#),
        "чужие подключения закрыты и на автопилоте"
    );
    assert!(
        line.contains("--strict-mcp-config"),
        "без выбора подключений нет"
    );
    let mut chosen = request;
    chosen.connections = vec!["claude.ai Buffer".to_owned()];
    assert!(!arguments(&chosen, &Start::New, Path::new("rules.txt"))
        .join(" ")
        .contains("--strict-mcp-config"));
    assert!(!app.sidebar.node_config("1").claude.autopilot);
    app.set_autopilot("205", false);
    let request = say(&mut app, "Ещё");
    assert!(arguments(&request, &Start::New, Path::new("rules.txt"))
        .join(" ")
        .contains(r#""--ask-first","read""#));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn answers_return_to_the_session_that_gave_the_task() {
    let (mut app, directory) = app_with_claude("claude_return", ClaudeAccess::Edit);
    app.apply_cmd(Command::AddObject {
        id: Some("1".to_owned()),
        name: "Отдел".to_owned(),
        kind: NodeKind::Department,
        author: None,
        at: Some([0, 0]),
        parent: None,
        direction: None,
        icon: None,
        description: None,
    });
    app.apply_cmd(Command::SetObjectParent {
        object: "205".to_owned(),
        parent: Some("1".to_owned()),
    });
    app.sync_canvas_from_engine();
    let config = app.sidebar.node_config("205");
    app.sidebar.set_node_config("1", config);
    let boss = SidebarTarget::resolve(&app.canvas.objects, Some("1"));
    app.sidebar.composer = "Нужны две картинки".to_owned();
    app.submit_sidebar_text(&boss);
    let asked = app.claude.queue.pop_back().unwrap();

    let mut tasks = Vec::new();
    for text in ["Первая", "Вторая"] {
        assert!(app.sidebar.append_routed_message_once(
            "205",
            "1",
            "Отдел",
            text.to_owned(),
            text.to_owned(),
            Vec::new(),
            1
        ));
        let session = app.sidebar.session_of_event("205", text).unwrap();
        let source = crate::app::sidebar::sessions::SessionLink {
            target_id: "1".to_owned(),
            session_id: asked.chat_session.clone(),
        };
        app.sidebar.link_session("205", &session, source);
        app.queue_node_agent_reply("205", 1).unwrap();
        tasks.push(app.claude.queue.pop_back().unwrap());
    }
    app.finish_claude(&asked, Ok("Поручил".to_owned()), None);
    for task in &tasks {
        app.finish_claude(
            task,
            Ok(format!("Готово: {}", task.prompt.lines().last().unwrap())),
            None,
        );
        app.return_answer("205", &task.chat_session);
        // Повторное событие ничего не добавляет.
        app.return_answer("205", &task.chat_session);
    }
    // Оба ответа пришли в разговор Отдела и разбираются одним ходом без нового номера передачи.
    assert_eq!(app.claude.queue.len(), 1);
    let next = app.claude.queue.back().unwrap();
    assert_eq!(
        (next.chat_session.as_str(), next.hop, next.from_user),
        (asked.chat_session.as_str(), 0, false)
    );
    assert!(next.prompt.contains("Готово: Первая") && next.prompt.contains("Готово: Вторая"));
    assert_eq!(
        app.sidebar
            .session("1", &asked.chat_session)
            .unwrap()
            .status,
        SessionStatus::Running
    );
    // Исполнитель не отправляет ответ вторым путём.
    let session = Some(tasks[0].chat_session.as_str());
    assert!(app
        .route_node_message(
            "205",
            session,
            "1",
            "Готово".to_owned(),
            Vec::new(),
            2,
            None
        )
        .unwrap_err()
        .contains("вернёт ответ"));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_chat_without_a_folder_works_in_the_usual_one() {
    let (mut app, directory) = app_with_claude("claude_usual_folder", ClaudeAccess::Edit);
    let mut config = app.sidebar.node_config("205");
    config.claude.folder.clear();
    app.sidebar.set_node_config("205", config.clone());
    let request = say(&mut app, "Сделай");
    assert!(
        std::path::Path::new(&request.folder).is_dir()
            && request.folder.contains("Проекты")
            && request.folder.ends_with("#205")
    );
    config.claude.folder = "C:\\нет такой".to_owned();
    app.sidebar.set_node_config("205", config);
    let target = SidebarTarget::resolve(&app.canvas.objects, Some("205"));
    assert!(app
        .submit_claude(&target, "x", "", "", "Сделай".to_owned(), true, 0)
        .is_err());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

fn shown(app: &PolygramApp) -> String {
    app.sidebar
        .shown_session("205")
        .map(|session| session.id.clone())
        .unwrap_or_default()
}

/// Пишет в чат, как это делает пользователь, и возвращает последний запрос очереди.
fn say(app: &mut PolygramApp, text: &str) -> Request {
    app.sidebar.composer = text.to_owned();
    let target = SidebarTarget::resolve(&app.canvas.objects, Some("205"));
    app.submit_sidebar_text(&target);
    app.claude.queue.back().cloned().expect("message is queued")
}

fn answer(app: &mut PolygramApp, request: &Request, session: &str) {
    app.claude
        .queue
        .retain(|queued| queued.request_id != request.request_id);
    let step = ClaudeStep {
        session: session.to_owned(),
        folder: request.folder.clone(),
        message: format!("{session}-answer"),
        total: Usage::default(),
    };
    app.finish_claude(request, Ok(format!("Ответ {session}")), Some(step));
}

#[test]
fn conversation_continues_and_a_task_gets_the_marked_work_as_text() {
    let (mut app, directory) = app_with_claude("claude_runs", ClaudeAccess::Edit);
    let first = say(&mut app, "Сделай");
    assert_eq!(app.claude_start(&first).0, Start::New);
    // Сообщение во время работы идёт в сессию этого запуска.
    let addition = say(&mut app, "И ещё логотип");
    assert_eq!(addition.chat_session, first.chat_session);
    answer(&mut app, &first, "s1");
    assert_eq!(
        app.claude_start(&addition).0,
        Start::Continue("s1".to_owned())
    );
    let session = |app: &PolygramApp, request: &Request| {
        app.sidebar
            .session("205", &request.chat_session)
            .unwrap()
            .status
    };
    assert_eq!(session(&app, &first), SessionStatus::Running);
    answer(&mut app, &addition, "s1");
    assert_eq!(session(&app, &first), SessionStatus::Done);

    // Следующее сообщение продолжает тот же разговор.
    let second = say(&mut app, "Ещё раз");
    assert_eq!(second.chat_session, first.chat_session);
    assert_eq!(
        app.claude_start(&second),
        (Start::Continue("s1".to_owned()), None)
    );
    answer(&mut app, &second, "s2");

    // Задача от другого узла идёт отдельно и человека из разговора не уводит.
    let mut count = 0;
    let mut task = |app: &mut PolygramApp| {
        count += 1;
        let text = format!("Задача {count}");
        let event = format!("task-{count}");
        assert!(app.sidebar.append_routed_message_once(
            "205",
            "1",
            "Отдел",
            text,
            event,
            Vec::new(),
            1
        ));
        assert!(app.queue_node_agent_reply("205", 1).unwrap());
        app.claude.queue.back().cloned().unwrap()
    };
    let routed = task(&mut app);
    assert_ne!(routed.chat_session, first.chat_session);
    assert_eq!(
        app.sidebar.shown_session("205").unwrap().id,
        first.chat_session
    );
    assert_eq!(app.claude_start(&routed), (Start::New, None));
    answer(&mut app, &routed, "t1");
    let back = say(&mut app, "Продолжим");
    assert_eq!(back.chat_session, first.chat_session);
    assert_eq!(app.claude_start(&back).0, Start::Continue("s2".to_owned()));
    answer(&mut app, &back, "s2");

    // Новая работа начинается с чистого листа: опыт узла лежит в навыках и памяти.
    for name in ["s3", "s4"] {
        let next = task(&mut app);
        assert_eq!(app.claude_start(&next), (Start::New, None));
        answer(&mut app, &next, name);
    }
    // Прошлые работы видны строками, разговор человека в них не входит.
    let works = app.sidebar.last_works("205", None);
    assert_eq!(works.len(), 3);
    assert!(works[0].ends_with("«Задача 3», готово. Ответ s4"));
    let target = SidebarTarget::resolve(&app.canvas.objects, Some("205"));
    assert!(app.node_state(&target, None).contains(&works[0]));
    assert!(!app.node_rules(&target).unwrap().contains(&works[0]));
    // Отказ «Только читать» агент объясняет словами настроек, а не названиями инструментов.
    let mut config = app.sidebar.node_config("205");
    for (access, told) in [(ClaudeAccess::Edit, false), (ClaudeAccess::Read, true)] {
        config.claude.access = access;
        app.sidebar.set_node_config("205", config.clone());
        assert_eq!(
            app.node_rules(&target)
                .unwrap()
                .contains("Читать и править файлы в папке"),
            told
        );
    }
    config.claude.access = ClaudeAccess::Edit;
    app.sidebar.set_node_config("205", config);
    let after = say(&mut app, "Чуть ярче");
    assert_eq!(after.chat_session, first.chat_session);
    assert_eq!(
        app.claude_start(&after),
        (Start::Continue("s2".to_owned()), None)
    );
    answer(&mut app, &after, "s2");

    app.sidebar.start_session("205");
    let clean = say(&mut app, "С нуля");
    assert_ne!(clean.chat_session, first.chat_session);
    assert_eq!(app.claude_start(&clean), (Start::New, None));

    // Первый запуск не удался: следующий знает, о чём шла речь.
    app.claude.queue.clear();
    app.finish_claude(&clean, Err("Нет связи".to_owned()), None);
    let retry = say(&mut app, "Попробуй ещё");
    assert_eq!(retry.chat_session, clean.chat_session);
    let (start, words) = app.claude_start(&retry);
    let words = words.unwrap();
    assert_eq!(start, Start::New);
    assert!(words.contains("Собеседник: С нуля") && !words.contains("Попробуй ещё"));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_lost_session_starts_again_with_the_whole_conversation() {
    let (mut app, directory) = app_with_claude("claude_lost", ClaudeAccess::Edit);
    let first = say(&mut app, "да");
    answer(&mut app, &first, "s1");
    // Слова звонка Claude Code не слышал; короткое «да» не путается с первым.
    let session = first.chat_session.clone();
    assert!(app.sidebar.append_to_session(
        "205",
        &session,
        "Сказано в звонке".to_owned(),
        "call".to_owned(),
        Vec::new()
    ));
    let second = say(&mut app, "да");
    let (start, words) = app.claude_start(&second);
    assert_eq!(start, Start::Continue("s1".to_owned()));
    assert_eq!(
        words.unwrap(),
        "Раньше в этом разговоре:\nТы: Сказано в звонке"
    );

    app.sidebar.forget_claude_session("205", "s1");
    let (start, words) = app.claude_start(&second);
    assert_eq!(start, Start::New);
    assert_eq!(
        words.unwrap(),
        "Раньше в этом разговоре:\nСобеседник: да\nТы: Ответ s1\nТы: Сказано в звонке"
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn branch_forks_the_chosen_answer_and_quotes_answers_of_other_models() {
    let (mut app, directory) = app_with_claude("claude_branch", ClaudeAccess::Edit);
    let first = say(&mut app, "Нарисуй бургер");
    answer(&mut app, &first, "good");
    let good = app.sidebar.chats["205"].last().unwrap().clone();
    let step = good.claude.clone().unwrap();
    let arguments = arguments(&first, &Start::Branch(step.clone()), Path::new("rules.txt"));
    assert!(arguments.windows(5).any(|part| part
        == [
            "--resume",
            "good",
            "--resume-session-at",
            "good-answer",
            "--fork-session"
        ]));

    let event_id = good.event_id.unwrap();
    for (claude, start) in [
        (Some(step.clone()), Start::Branch(step)),
        (None, Start::New),
    ] {
        for message in app.sidebar.chats.get_mut("205").unwrap() {
            if message.event_id.as_deref() == Some(&event_id) {
                message.claude.clone_from(&claude);
            }
        }
        // Ветка не попадает в сессию идущего запуска.
        assert!(app
            .sidebar
            .begin_branch("205", &event_id, "Повтори этот результат"));
        assert!(app.queue_node_agent_reply("205", 0).unwrap());
        let request = app.claude.queue.back().cloned().unwrap();
        assert_ne!(request.chat_session, first.chat_session);
        assert_eq!(request.access, ClaudeAccess::Edit);
        let (found, quoted) = app.claude_start(&request);
        assert_eq!(found, start);
        assert_eq!(
            quoted.is_some_and(|text| text.contains("Ответ good")),
            start == Start::New
        );
    }
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn an_important_step_in_a_meeting_waits_there_and_stopping_refuses_it() {
    let (mut app, directory) = app_with_claude("claude_meeting", ClaudeAccess::Auto);
    let line = json!({ "type": "result", "subtype": "success", "stop_reason": "tool_deferred", "result": "", "session_id": "s1",
        "deferred_tool_use": { "id": "toolu_1", "name": "Bash", "input": { "command": "git push" } } });
    let Some(Event::Finished {
        asked: Some(step), ..
    }) = parse(&line.to_string()).pop()
    else {
        panic!("step is asked")
    };
    app.sidebar.pick_meeting(None);
    app.sidebar
        .meeting_draft
        .as_mut()
        .unwrap()
        .members
        .push("205".to_owned());
    app.save_draft();
    let id = app.sidebar.selected_tree.clone().unwrap();
    let ask = |app: &mut PolygramApp| {
        app.say_in_meeting(&id, "Отправь", None);
        app.tick_meetings();
        let request = app.claude.queue.pop_front().expect("work is queued");
        assert!(
            request.by_person() && !request.from_user,
            "важный шаг не считается разрешённым"
        );
        app.ask_person(&request, &step);
        app.tick_meetings();
        request.chat_session
    };
    let session = ask(&mut app);
    let (node, text, widgets) = app.meeting_question(&id).expect("question is shown");
    assert!(node == "205" && text.contains("git push") && widgets.len() == 1);
    assert!(app.sidebar.meeting_waits(&app.sidebar.meetings[&id]));
    app.answer_step("205", &session, "toolu_1", true, Grant::Once)
        .unwrap();
    assert!(app.meeting_question(&id).is_none());
    assert!(app.claude.queue[0].decision.as_ref().unwrap().allow);

    assert_eq!(ask(&mut app), session, "участник продолжает свою сессию");
    app.stop_round(&id);
    assert!(
        app.claude.queue.is_empty()
            && app
                .answer_step("205", &session, "toolu_1", true, Grant::Once)
                .is_err()
    );
    assert!(!app
        .sidebar
        .session("205", &session)
        .unwrap()
        .status
        .is_open());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn an_attached_file_is_open_to_the_agent_and_a_named_one_is_not() {
    let (mut app, directory) = app_with_claude("claude_attached", ClaudeAccess::Read);
    let file = |path: &str| ChatWidget::File {
        title: "Файл".to_owned(),
        path: path.to_owned(),
        open_label: "Открыть".to_owned(),
    };
    let folder = directory.to_string_lossy().into_owned();
    app.sidebar.pending_attachments = vec![file("C:\\Мои документы\\План (1).docx"), file(&folder)];
    let request = say(&mut app, "Прочти");
    let session = request.chat_session.clone();
    let common = super::default_folder().unwrap();
    let made = format!("{common}\\Фото\\кадр.png");
    // Агент назвал в ответе чужой файл компьютера и файл из общей папки агентов.
    app.sidebar.append_widget_message_once(
        "205",
        MessageRole::Agent,
        "Готово".to_owned(),
        "answer".to_owned(),
        vec![file("C:\\Тайна.txt"), file(&made)],
    );
    app.sidebar
        .chats
        .get_mut("205")
        .unwrap()
        .last_mut()
        .unwrap()
        .session_id = Some(session.clone());
    let files = app.attached_files("205", &session);
    assert!(
        files.contains(&made) && !files.iter().any(|path| path.contains("Тайна")),
        "{files:?}"
    );
    assert!(app.attached_files("205", "другая").is_empty());
    let line = arguments(
        &Request {
            attached: files,
            ..request
        },
        &Start::New,
        Path::new("rules.txt"),
    )
    .join(" ");
    assert!(
        line.contains(r"Read(//c/Мои документы/План \\(1\\).docx)"),
        "{line}"
    );
    assert!(
        line.contains(&format!(
            "{}/**)",
            folder.replace('\\', "/").split_once(':').unwrap().1
        )),
        "{line}"
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

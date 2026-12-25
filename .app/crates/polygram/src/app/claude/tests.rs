use serde_json::json;

use super::run::{arguments, parse, Event};
use super::*;
use crate::app::sidebar::state::{MessageRole, NodeAgentConfig, NodeEntityKind};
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
                session: "old".to_owned(),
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
        prompt: "Сделай".to_owned(),
        system: "Контекст".to_owned(),
        folder: app.sidebar.node_config("205").claude.folder,
        access,
        start: Start::Chat,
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
    let done = json!({"type": "result", "subtype": "success", "is_error": false, "result": "Да", "session_id": "s"});
    assert_eq!(
        parse(&done.to_string()),
        [Event::Finished { result: Ok("Да".to_owned()), session: "s".to_owned() }]
    );
    // Такой ответ Claude Code действительно присылает при пустом балансе.
    let unpaid = json!({"type": "result", "subtype": "success", "is_error": true, "result": "Credit balance is too low", "session_id": "s"});
    let events = parse(&unpaid.to_string());
    assert!(matches!(&events[0], Event::Finished { result: Err(error), .. } if error.contains("балансе")));
    assert!(parse("не json").is_empty());
}

#[test]
fn command_never_bypasses_permissions_and_reading_gets_no_map_tools() {
    let (app, directory) = app_with_claude("claude_arguments", ClaudeAccess::Read);
    for access in ClaudeAccess::ALL {
        let arguments = arguments(&request(&app, access), "old");
        assert!(!arguments.iter().any(|argument| argument.contains("bypass") || argument.contains("dangerously")));
        assert!(arguments.windows(2).any(|pair| pair == ["--permission-prompts", "none"]));
        assert!(arguments.windows(2).any(|pair| pair == ["--resume", "old"]));
        assert_eq!(
            arguments.iter().any(|argument| argument == "mcp__polygram"),
            access != ClaudeAccess::Read
        );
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
    let request = request(&app, ClaudeAccess::Edit);
    let step = ClaudeStep {
        session: "new".to_owned(),
        folder: request.folder.clone(),
        message: "m1".to_owned(),
    };
    app.finish_claude(
        &request,
        Ok("Готово: `бургер.png`, а `нет.png` не вышел.".to_owned()),
        Some(step.clone()),
    );

    let answer = app.sidebar.chats["205"].last().unwrap();
    assert_eq!(answer.role, MessageRole::Agent);
    assert_eq!(answer.claude.as_ref(), Some(&step));
    assert!(matches!(answer.widgets.as_slice(), [ChatWidget::Image { title, .. }] if title == "бургер.png"));
    assert_eq!(app.sidebar.session("205", &chat_session).unwrap().status, SessionStatus::Done);
    assert_eq!(app.sidebar.node_config("205").claude.session, "new");
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn only_the_users_own_message_gets_the_chosen_access() {
    if run::program().is_err() {
        return;
    }
    let (mut app, directory) = app_with_claude("claude_access", ClaudeAccess::Auto);
    let target = SidebarTarget::resolve(&app.canvas.objects, Some("205"));
    app.submit_claude(&target, "a", "Сделай".to_owned(), true, None).unwrap();
    app.submit_claude(&target, "b", "Сделай".to_owned(), false, None).unwrap();
    assert_eq!(app.claude.queue[0].access, ClaudeAccess::Auto);
    assert_eq!(app.claude.queue[1].access, ClaudeAccess::Read);
    assert!(app.claude.activity("205").is_some());
    app.stop_claude("205");
    assert!(app.claude.activity("205").is_none());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn branch_forks_the_chosen_answer_and_quotes_answers_of_other_models() {
    let (mut app, directory) = app_with_claude("claude_branch", ClaudeAccess::Edit);
    let mut branch = request(&app, ClaudeAccess::Edit);
    let step = ClaudeStep {
        session: "good".to_owned(),
        folder: branch.folder.clone(),
        message: "m1".to_owned(),
    };
    branch.start = Start::Branch(step.clone());
    let arguments = arguments(&branch, "old");
    assert!(!arguments.iter().any(|argument| argument == "old"));
    assert!(arguments
        .windows(5)
        .any(|part| part == ["--resume", "good", "--resume-session-at", "m1", "--fork-session"]));

    if run::program().is_ok() {
        app.sidebar.append_message_once(
            "205",
            MessageRole::Agent,
            "Удачный бургер".to_owned(),
            "good-answer".to_owned(),
        );
        for claude in [Some(step.clone()), None] {
            let message = app.sidebar.chats.get_mut("205").unwrap().iter_mut();
            message
                .filter(|message| message.event_id.as_deref() == Some("good-answer"))
                .for_each(|message| message.claude.clone_from(&claude));
            assert!(app.sidebar.begin_branch("205", "good-answer", "Повтори этот результат"));
            assert!(app.queue_node_agent_reply("205", 0).unwrap());
        }
        assert_eq!(app.claude.queue[0].start, Start::Branch(step));
        assert_eq!(app.claude.queue[0].access, ClaudeAccess::Edit);
        assert!(!app.claude.queue[0].prompt.contains("Удачный бургер"));
        assert_eq!(app.claude.queue[1].start, Start::New);
        assert!(app.claude.queue[1].prompt.contains("Удачный бургер"));
    }
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

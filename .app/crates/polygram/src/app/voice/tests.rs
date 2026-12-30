use super::*;

#[test]
fn reads_python_diagnostic_status() {
    let status: VoiceStatus = serde_json::from_str(
        r#"{"mode":"gemini","state":"listening","last_heard":"Поли","response":"Слушаю","error":"","level":0.25,"pid":42,"updated_at":"now"}"#,
    )
    .expect("voice status");
    assert_eq!(status.mode, "gemini");
    assert_eq!(status.state, "listening");
    assert_eq!(status.last_heard, "Поли");
    assert_eq!(status.pid, 42);
    assert_eq!(status.level, 0.25);
}

#[test]
fn changing_stopped_voice_mode_clears_previous_error() {
    let mut state = VoiceState::default();
    assert_eq!(state.mode, VoiceMode::GeminiLive);
    state.status.error = "old error".to_owned();
    state.set_mode(VoiceMode::Local);
    assert_eq!(state.mode, VoiceMode::Local);
    assert_eq!(state.status.mode, "local");
    assert!(state.status.error.is_empty());
    assert!(!state.active());
}

#[test]
fn talk_action_always_selects_gemini_live() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_talk_gemini_live");
    app.voice.set_mode(VoiceMode::Local);
    app.voice.gemini_key.clear();
    app.toggle_call(&crate::app::sidebar::model::SidebarTarget::poly());
    assert_eq!(app.voice.mode(), VoiceMode::GeminiLive);
    assert!(!app.voice.active());
    assert!(!app.voice.status.error.is_empty());
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove Gemini Live toggle test directory");
}

#[test]
fn panel_data_exposes_live_button_status() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_button_status");
    assert_eq!(
        app.voice.panel_data("agent-poly", false).button_status,
        "Звонок"
    );
    assert_eq!(app.voice.text_model(), DEFAULT_TEXT_MODEL);
    app.voice.set_text_model(" custom-text-model ".to_owned());
    assert_eq!(app.voice.text_model(), "custom-text-model");
    app.voice.fail("Нет соединения".to_owned());
    assert_eq!(
        app.voice.panel_data("agent-poly", false).button_status,
        "Ошибка"
    );
    assert!(app
        .voice
        .panel_data("agent-poly", false)
        .status_title
        .contains("Gemini Live"));
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove voice status test directory");
}

#[test]
fn typed_result_becomes_one_agent_message_and_is_durable() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_typed_result");
    let requests = directory.join("poly-requests");
    app.voice.requests_path = requests.clone();
    std::fs::create_dir_all(&requests).expect("create request directory");
    let path = requests.join("request-1.result.json");
    std::fs::write(
        &path,
        r#"{"request_id":"request-1","state":"completed","response":"Процесс создан.","error":""}"#,
    )
    .expect("write typed result");
    app.tick_voice();
    let messages = &app.sidebar.chats["agent-poly"];
    assert_eq!(messages.len(), 1);
    assert_eq!(
        messages[0].role,
        super::super::sidebar::state::MessageRole::Agent
    );
    assert_eq!(messages[0].text, "Процесс создан.");
    assert_eq!(messages[0].event_id.as_deref(), Some("request-1:agent"));
    assert!(!path.exists());
    app.tick_voice();
    assert_eq!(app.sidebar.chats["agent-poly"].len(), 1);
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove typed result test directory");
}

#[test]
fn voice_turn_becomes_user_and_agent_messages_once() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_turn_messages");
    let events = directory.join("poly-events");
    app.voice.events_path = events.clone();
    std::fs::create_dir_all(&events).expect("create voice event directory");
    let path = events.join("session-1.json");
    std::fs::write(
        &path,
        r#"{"event_id":"session-1","last_heard":"Создай процесс","response":"Создано"}"#,
    )
    .expect("write voice event");
    app.tick_voice();
    app.tick_voice();
    let messages = &app.sidebar.chats["agent-poly"];
    assert_eq!(messages.len(), 2);
    assert_eq!(
        messages[0].role,
        super::super::sidebar::state::MessageRole::User
    );
    assert_eq!(messages[0].text, "Создай процесс");
    assert_eq!(
        messages[1].role,
        super::super::sidebar::state::MessageRole::Agent
    );
    assert_eq!(messages[1].text, "Создано");
    assert!(!path.exists());
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove voice turn test directory");
}

#[test]
fn poly_without_a_key_answers_herself_and_offers_to_connect() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_poly_submit");
    app.sidebar.composer = "Напиши три идеи для блога".to_owned();
    app.voice.gemini_key.clear();
    app.submit_poly_text();
    assert!(app.sidebar.composer.is_empty());
    assert!(!app.sidebar.has_pending_replies());
    assert!(!app.voice.text_request_active());
    let messages = &app.sidebar.chats["agent-poly"];
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].text, "Напиши три идеи для блога");
    assert!(
        messages[1].text.contains("нужно подключение"),
        "{}",
        messages[1].text
    );
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove Poly submit test directory");
}

#[test]
fn a_person_goes_before_work_the_agents_started() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_person_first");
    app.voice.text_request = Some(super::text_request::TextRequest::pending_for_tests(
        "now".to_owned(),
        "205".to_owned(),
        directory.join("now.result.json"),
    ));
    for (id, hop) in [
        ("person 1", 0),
        ("agent 1", 1),
        ("agent 2", 2),
        ("person 2", 0),
    ] {
        let spec = super::text_request::TextRequestSpec {
            request_id: id.to_owned(),
            target_id: "206".to_owned(),
            text: String::new(),
            history: Vec::new(),
            files: Vec::new(),
            config: app.voice.text_config(),
            system_instruction: None,
            node_state: String::new(),
            poly_description: String::new(),
            user_name: String::new(),
            trigger_event_id: None,
            hop,
            poly_memory: String::new(),
        };
        app.voice.start_text_request(spec).expect("queue request");
    }
    let queue: Vec<_> = app
        .voice
        .pending_text_requests
        .iter()
        .map(|spec| spec.request_id.as_str())
        .collect();
    assert_eq!(queue, ["person 1", "person 2", "agent 1", "agent 2"]);
    app.voice.text_request = None;
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove test directory");
}

#[test]
fn queued_node_request_starts_after_previous_and_keeps_target() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_node_queue");
    let requests = directory.join("requests");
    std::fs::create_dir_all(&requests).expect("create requests directory");
    app.voice.requests_path = requests.clone();
    let first_result = requests.join("first.result.json");
    std::fs::write(
        &first_result,
        r#"{"request_id":"first","target_id":"205","state":"completed","response":"Первый","error":""}"#,
    )
    .expect("write first result");
    app.voice.text_request = Some(super::text_request::TextRequest::pending_for_tests(
        "first".to_owned(),
        "205".to_owned(),
        first_result,
    ));
    app.voice.gemini_key.clear();
    app.voice
        .start_text_request(super::text_request::TextRequestSpec {
            request_id: "second".to_owned(),
            target_id: "206".to_owned(),
            text: "Второй запрос".to_owned(),
            history: Vec::new(),
            files: Vec::new(),
            config: app.voice.text_config(),
            system_instruction: Some("Второй узел".to_owned()),
            node_state: String::new(),
            poly_description: String::new(),
            user_name: String::new(),
            trigger_event_id: None,
            hop: 0,
            poly_memory: String::new(),
        })
        .expect("queue second request");
    assert_eq!(app.voice.pending_text_requests.len(), 1);
    assert!(app.voice.text_target_active("205"));
    assert!(app.voice.text_target_active("206"));

    app.tick_voice();
    assert!(app.voice.pending_text_requests.is_empty());
    assert_eq!(app.sidebar.chats["205"][0].text, "Первый");
    assert!(app.voice.pending_events.iter().any(|event| {
        event.event_id == "second" && event.target_id == "206" && !event.error.is_empty()
    }));
    app.tick_voice();
    assert!(app.sidebar.chats["206"][0].text.contains("Не удалось"));

    drop(app);
    std::fs::remove_dir_all(directory).expect("remove queue test directory");
}

#[test]
fn provider_used_by_nodes_reveals_cross_provider_settings() {
    use crate::app::voice::ModelProvider;

    let mut state = VoiceState::default();
    for capability in [
        ModelCapability::Text,
        ModelCapability::Image,
        ModelCapability::Video,
        ModelCapability::Voice,
    ] {
        state.set_provider(capability, ModelProvider::Gemini);
    }
    state.set_node_type_model(
        crate::app::sidebar::model::SidebarTargetKind::Process,
        "litellm:local/model".to_owned(),
    );

    let node_models = vec![
        state
            .node_type_model(crate::app::sidebar::model::SidebarTargetKind::Department)
            .to_owned(),
        state
            .node_type_model(crate::app::sidebar::model::SidebarTargetKind::Process)
            .to_owned(),
    ];
    let node_models_refs: Vec<&String> = node_models.iter().collect();
    assert!(
        state.provider_used_by_nodes(ModelProvider::Gemini, &node_models_refs),
        "общая модель Gemini должна показывать ключ Gemini"
    );
    assert!(
        state.provider_used_by_nodes(ModelProvider::LiteLlm, &node_models_refs),
        "override узла LiteLLM должен показывать настройки LiteLLM"
    );
    for capability in [
        ModelCapability::Text,
        ModelCapability::Image,
        ModelCapability::Video,
        ModelCapability::Voice,
    ] {
        state.set_provider(capability, ModelProvider::LiteLlm);
    }
    state.set_node_type_model(
        crate::app::sidebar::model::SidebarTargetKind::Process,
        "gemini:gemini-3.5-flash-lite".to_owned(),
    );

    let node_models = vec![
        state
            .node_type_model(crate::app::sidebar::model::SidebarTargetKind::Department)
            .to_owned(),
        state
            .node_type_model(crate::app::sidebar::model::SidebarTargetKind::Process)
            .to_owned(),
    ];
    let node_models_refs: Vec<&String> = node_models.iter().collect();
    assert!(
        state.provider_used_by_nodes(ModelProvider::LiteLlm, &node_models_refs),
        "общая модель LiteLLM должна показывать ключ LiteLLM"
    );
    assert!(
        state.provider_used_by_nodes(ModelProvider::Gemini, &node_models_refs),
        "override узла Gemini должен показывать настройки Gemini"
    );
}

#[test]
fn queued_request_refreshes_history_with_previous_answer_but_not_later_user_commands() {
    use crate::app::sidebar::model::SidebarTarget;
    use polygram_core::{Command, NodeKind};

    let (mut app, directory) = crate::app::test_support::test_app("voice_refreshed_queue");
    app.apply_cmd(Command::AddObject {
        id: Some("205".to_owned()),
        name: "Процесс".to_owned(),
        kind: NodeKind::Process,
        author: None,
        at: None,
        parent: None,
        direction: None,
        icon: None,
        description: None,
    });
    // Здесь проверяются ответы агента, а новые узлы исполняет «Я».
    app.sidebar.node_configs.clear();
    app.voice.text_request = Some(super::text_request::TextRequest::pending_for_tests(
        "first".to_owned(),
        "205".to_owned(),
        directory.join("first.result.json"),
    ));
    app.sidebar.append_message_once(
        "205",
        super::super::sidebar::state::MessageRole::User,
        "M1".to_owned(),
        "m1".to_owned(),
    );
    app.sidebar.composer = "M2: учти предыдущий ответ".to_owned();
    let target = SidebarTarget::resolve(&app.engine.geometry().objects, Some("205"));
    app.submit_sidebar_text(&target);
    app.sidebar.append_message_once(
        "205",
        super::super::sidebar::state::MessageRole::Agent,
        "R1: результат первого запроса".to_owned(),
        "r1".to_owned(),
    );
    app.sidebar.append_message_once(
        "205",
        super::super::sidebar::state::MessageRole::User,
        "M3: отдельное будущее поручение".to_owned(),
        "m3".to_owned(),
    );

    let expected_trigger_id = app.sidebar.chats["205"][1].event_id.clone();
    app.refresh_queued_text_requests();
    let queued = &app.voice.pending_text_requests[0];
    assert_eq!(
        queued.trigger_event_id.as_deref(),
        expected_trigger_id.as_deref()
    );
    assert!(queued.text.contains("M2: учти предыдущий ответ"));
    let history = queued
        .history
        .iter()
        .map(|message| message.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(history, vec!["M1", "R1: результат первого запроса"]);
    assert!(!history.iter().any(|text| text.contains("M3")));

    drop(app);
    std::fs::remove_dir_all(directory).expect("remove refreshed queue test directory");
}

#[test]
fn attachment_only_submission_is_not_lost_or_replaced_by_previous_command() {
    use crate::app::sidebar::model::SidebarTarget;
    use crate::app::sidebar::state::ChatWidget;
    use polygram_core::{Command, NodeKind};

    let (mut app, directory) = crate::app::test_support::test_app("voice_attachment_only");
    app.apply_cmd(Command::AddObject {
        id: Some("205".to_owned()),
        name: "Процесс".to_owned(),
        kind: NodeKind::Process,
        author: None,
        at: None,
        parent: None,
        direction: None,
        icon: None,
        description: None,
    });
    // Здесь проверяются ответы агента, а новые узлы исполняет «Я».
    app.sidebar.node_configs.clear();
    app.voice.text_request = Some(super::text_request::TextRequest::pending_for_tests(
        "active".to_owned(),
        "205".to_owned(),
        directory.join("active.result.json"),
    ));
    app.sidebar.append_message_once(
        "205",
        super::super::sidebar::state::MessageRole::User,
        "Прежняя команда".to_owned(),
        "previous-user".to_owned(),
    );
    app.sidebar.append_message_once(
        "205",
        super::super::sidebar::state::MessageRole::Agent,
        "Прежний ответ".to_owned(),
        "previous-agent".to_owned(),
    );
    app.sidebar.pending_attachments = vec![ChatWidget::File {
        title: "Доказательство".to_owned(),
        path: "proof.pdf".to_owned(),
        open_label: "Открыть".to_owned(),
    }];
    let target = SidebarTarget::resolve(&app.engine.geometry().objects, Some("205"));
    app.submit_sidebar_text(&target);

    assert_eq!(app.sidebar.chats["205"].len(), 3);
    assert!(app.sidebar.chats["205"][2].text.is_empty());
    assert_eq!(app.sidebar.chats["205"][2].widgets.len(), 1);
    assert!(app.sidebar.pending_attachments.is_empty());
    assert_eq!(app.voice.pending_text_requests.len(), 1);
    let queued_text = &app.voice.pending_text_requests[0].text;
    assert!(queued_text.contains("proof.pdf"), "{queued_text}");
    assert!(!queued_text.contains("Прежняя команда"), "{queued_text}");

    app.sidebar.append_message_once(
        "205",
        super::super::sidebar::state::MessageRole::Agent,
        "Новый ответ".to_owned(),
        "new-agent".to_owned(),
    );
    let _ = app.queue_node_agent_reply("205", 0);
    assert_eq!(app.voice.pending_text_requests.len(), 1);

    drop(app);
    std::fs::remove_dir_all(directory).expect("remove attachment-only test directory");
}

#[test]
fn human_node_waits_for_manual_reply_without_starting_llm() {
    use crate::app::sidebar::model::SidebarTarget;
    use crate::app::sidebar::state::{NodeAgentConfig, NodeEntityKind};
    use polygram_core::{Command, NodeKind};

    let (mut app, directory) = crate::app::test_support::test_app("voice_human_node");
    app.apply_cmd(Command::AddObject {
        id: Some("205".to_owned()),
        name: "Человек".to_owned(),
        kind: NodeKind::Process,
        author: None,
        at: None,
        parent: None,
        direction: None,
        icon: None,
        description: None,
    });
    app.sidebar.set_node_config(
        "205",
        NodeAgentConfig {
            entity: NodeEntityKind::Human,
            model: String::new(),
            ..Default::default()
        },
    );
    let target = SidebarTarget::resolve(&app.engine.geometry().objects, Some("205"));
    app.sidebar.composer = "Нужен ручной ответ".to_owned();
    app.submit_sidebar_text(&target);
    assert_eq!(app.sidebar.chats["205"].len(), 1);
    assert!(app.sidebar.awaiting_human_reply("205"));
    assert!(!app.voice.text_request_active());

    app.sidebar.composer = "Отвечаю сам".to_owned();
    app.submit_human_reply(&target);
    assert_eq!(app.sidebar.chats["205"].len(), 2);
    assert_eq!(
        app.sidebar.chats["205"][1].role,
        super::super::sidebar::state::MessageRole::Agent
    );
    assert!(!app.sidebar.awaiting_human_reply("205"));
    assert!(!app.voice.text_request_active());

    drop(app);
    std::fs::remove_dir_all(directory).expect("remove human node test directory");
}

#[test]
fn node_models_inherit_application_type_and_node_with_provider_override() {
    use crate::app::sidebar::model::SidebarTargetKind;

    let mut state = VoiceState::default();
    state.set_text_model("app-model".to_owned());
    state.set_node_type_model(
        SidebarTargetKind::Process,
        "litellm:process-model".to_owned(),
    );

    let inherited = state.node_text_config(SidebarTargetKind::Process, "");
    assert_eq!(inherited.source, NodeModelSource::NodeType);
    assert_eq!(inherited.config.model, "process-model");
    assert_eq!(inherited.config.provider, ModelProvider::LiteLlm);

    let own = state.node_text_config(SidebarTargetKind::Process, "gemini:own-model");
    assert_eq!(own.source, NodeModelSource::Node);
    assert_eq!(own.config.model, "own-model");
    assert_eq!(own.config.provider, ModelProvider::Gemini);

    let nim = state.node_text_config(
        SidebarTargetKind::Process,
        "black-forest-labs/flux.2-klein-4b",
    );
    assert_eq!(nim.config.provider, ModelProvider::LiteLlm);
    assert_eq!(nim.config.model, "black-forest-labs/flux.2-klein-4b");

    let application = state.node_text_config(SidebarTargetKind::Department, "  ");
    assert_eq!(application.source, NodeModelSource::Application);
    assert_eq!(application.config.model, "app-model");
    assert_eq!(application.config.provider, ModelProvider::Gemini);
}

#[test]
fn queued_answers_stay_in_one_conversation() {
    use super::super::sidebar::sessions::SessionStatus;
    use crate::app::sidebar::model::SidebarTarget;
    use polygram_core::{Command, NodeKind};

    let (mut app, directory) = crate::app::test_support::test_app("voice_sessions_queue");
    app.apply_cmd(Command::AddObject {
        id: Some("205".to_owned()),
        name: "Процесс".to_owned(),
        kind: NodeKind::Process,
        author: None,
        at: None,
        parent: None,
        direction: None,
        icon: None,
        description: None,
    });
    // Здесь проверяются ответы агента, а новые узлы исполняет «Я».
    app.sidebar.node_configs.clear();
    app.voice.text_request = Some(super::text_request::TextRequest::pending_for_tests(
        "busy".to_owned(),
        "206".to_owned(),
        directory.join("busy.result.json"),
    ));
    let target = SidebarTarget::resolve(&app.engine.geometry().objects, Some("205"));
    for text in ["Первый запрос", "Второй запрос"] {
        app.sidebar.composer = text.to_owned();
        app.submit_sidebar_text(&target);
    }
    let requests: Vec<String> = app
        .voice
        .pending_text_requests
        .iter()
        .map(|spec| spec.request_id.clone())
        .collect();
    assert_eq!(requests.len(), 2);
    for (request, error) in requests.iter().zip(["", "сбой модели"]) {
        app.voice.queue_event(super::protocol::VoiceMessageEvent {
            event_id: request.clone(),
            target_id: "205".to_owned(),
            last_heard: String::new(),
            response: "Ответ".to_owned(),
            error: error.to_owned(),
            call: false,
            usage: Default::default(),
            path: std::path::PathBuf::new(),
        });
    }
    app.tick_voice();

    let sessions = app.sidebar.chat_sessions("205");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].title, "Первый запрос");
    assert_eq!(sessions[0].status, SessionStatus::Error);
    assert!(sessions[0].open_cycles.is_empty());
    assert!(app.sidebar.chats["205"]
        .iter()
        .all(|message| message.session_id.as_ref() == Some(&sessions[0].id)));

    drop(app);
    std::fs::remove_dir_all(directory).expect("remove sessions queue directory");
}

#[test]
fn voice_turns_continue_one_finished_poly_session() {
    use super::super::sidebar::sessions::{SessionInitiator, SessionStatus};

    let (mut app, directory) = crate::app::test_support::test_app("voice_sessions_turn");
    app.sidebar
        .append_voice_turn("live:1", "Создай отдел", "Готово", "");
    app.sidebar.append_voice_turn("live:2", "Прервано", "", "");
    let sessions = app.sidebar.chat_sessions("agent-poly");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].initiator, SessionInitiator::Voice);
    assert_eq!(sessions[0].status, SessionStatus::Done);
    assert!(!sessions[0].archived);
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove voice turn directory");
}

#[test]
fn poly_session_stays_running_until_every_queued_answer_and_keeps_its_memory() {
    use super::super::sidebar::sessions::SessionStatus;
    use crate::app::sidebar::model::{SidebarTarget, AGENT_ROOT_ID};

    let (mut app, directory) = crate::app::test_support::test_app("voice_sessions_poly");
    app.voice.text_request = Some(super::text_request::TextRequest::pending_for_tests(
        "busy".to_owned(),
        "206".to_owned(),
        directory.join("busy.result.json"),
    ));
    app.sidebar.append_voice_turn("a", "Тема А", "Ответ А", "");
    let first = app.sidebar.chat_sessions(AGENT_ROOT_ID)[0].id.clone();
    app.sidebar.start_poly_session();
    app.sidebar.append_voice_turn("b", "Тема Б", "Ответ Б", "");
    app.sidebar.view_session(AGENT_ROOT_ID, &first);
    for text in ["Раз", "Два"] {
        app.sidebar.composer = text.to_owned();
        app.submit_sidebar_text(&SidebarTarget::poly());
    }
    // Продолженная сессия помнит свои сообщения, а не более поздние из другой.
    for _ in 0..2 {
        let history = &app.voice.pending_text_requests[0].history;
        let texts: Vec<&str> = history.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(texts, ["Тема А", "Ответ А"]);
        app.refresh_queued_text_requests();
    }

    let requests: Vec<String> = app
        .voice
        .pending_text_requests
        .iter()
        .map(|spec| spec.request_id.clone())
        .collect();
    assert_eq!(requests.len(), 2);
    for (request, expected) in requests
        .iter()
        .zip([SessionStatus::Running, SessionStatus::Done])
    {
        assert!(app.sidebar.append_voice_turn(request, "", "Готово", ""));
        let session = app.sidebar.session(AGENT_ROOT_ID, &first).unwrap();
        assert_eq!(session.status, expected);
    }
    assert_eq!(app.sidebar.chat_sessions(AGENT_ROOT_ID).len(), 2);
    let own = app.sidebar.chats[AGENT_ROOT_ID]
        .iter()
        .filter(|message| message.session_id.as_deref() == Some(&first))
        .count();
    assert_eq!(own, 6);
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove poly sessions directory");
}

#[test]
fn poly_description_reaches_only_poly_requests_and_refreshes_in_the_queue() {
    use crate::app::sidebar::model::{SidebarTarget, AGENT_ROOT_ID};
    use polygram_core::{Command, NodeKind};

    let (mut app, directory) = crate::app::test_support::test_app("voice_poly_description");
    app.apply_cmd(Command::AddObject {
        id: Some("205".to_owned()),
        name: "Процесс".to_owned(),
        kind: NodeKind::Process,
        author: None,
        at: None,
        parent: None,
        direction: None,
        icon: None,
        description: None,
    });
    // Здесь проверяются ответы агента, а новые узлы исполняет «Я».
    app.sidebar.node_configs.clear();
    app.voice.text_request = Some(super::text_request::TextRequest::pending_for_tests(
        "busy".to_owned(),
        "206".to_owned(),
        directory.join("busy.result.json"),
    ));
    app.sidebar.poly_description = "Контекст Поли".to_owned();
    app.sidebar.user_name = "Андрей".to_owned();
    for target in [AGENT_ROOT_ID, "205"] {
        app.sidebar.composer = "Запрос".to_owned();
        let target = SidebarTarget::resolve(&app.engine.geometry().objects, Some(target));
        app.submit_sidebar_text(&target);
    }
    let descriptions = |app: &crate::app::PolygramApp| -> Vec<String> {
        app.voice
            .pending_text_requests
            .iter()
            .map(|spec| spec.poly_description.clone())
            .collect()
    };
    assert_eq!(descriptions(&app), ["Контекст Поли", ""]);
    let names: Vec<_> = app
        .voice
        .pending_text_requests
        .iter()
        .map(|spec| spec.user_name.as_str())
        .collect();
    assert_eq!(names, ["Андрей", ""]);
    app.sidebar.poly_description = "Новый контекст".to_owned();
    app.refresh_queued_text_requests();
    assert_eq!(descriptions(&app), ["Новый контекст", ""]);
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove poly description directory");
}

#[test]
fn agent_handoff_links_sessions_and_memory_spans_them() {
    use crate::app::sidebar::{model::SidebarTarget, sessions::SessionStatus};
    use polygram_core::{Command, NodeKind};

    let (mut app, directory) = crate::app::test_support::test_app("voice_sessions_handoff");
    for (id, kind, parent) in [
        ("1", NodeKind::Department, None),
        ("205", NodeKind::Process, Some("1".to_owned())),
    ] {
        app.apply_cmd(Command::AddObject {
            id: Some(id.to_owned()),
            name: format!("Узел {id}"),
            kind,
            author: None,
            at: None,
            parent,
            direction: None,
            icon: None,
            description: None,
        });
    }
    // Здесь проверяются ответы агента, а новые узлы исполняет «Я».
    app.sidebar.node_configs.clear();
    // Занятый запрос удерживает очередь, поэтому внешние процессы не запускаются.
    app.voice.text_request = Some(super::text_request::TextRequest::pending_for_tests(
        "busy".to_owned(),
        "206".to_owned(),
        directory.join("busy.result.json"),
    ));
    let target = SidebarTarget::resolve(&app.engine.geometry().objects, Some("1"));
    for text in ["Первый запрос", "Второй запрос"] {
        app.sidebar.composer = text.to_owned();
        app.submit_sidebar_text(&target);
    }
    let history = &app.voice.pending_text_requests.back().unwrap().history;
    assert!(
        history
            .iter()
            .any(|message| message.text.contains("Первый запрос")),
        "агент помнит прошлую сессию своего узла"
    );

    let routed = app
        .route_node_message(
            "1",
            None,
            "205",
            "Сделай часть".to_owned(),
            Vec::new(),
            1,
            None,
        )
        .expect("route to child");
    let id = app
        .sidebar
        .session_of_event("205", &routed.event_id)
        .unwrap();
    let session = app.sidebar.session("205", &id).unwrap();
    assert_eq!(session.status, SessionStatus::Running);
    let source = session.source.as_ref().expect("ссылка на исходную сессию");
    assert_eq!(source.target_id, "1");
    assert!(app.sidebar.session("1", &source.session_id).is_some());
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove handoff directory");
}

#[test]
fn call_status_belongs_only_to_the_called_chat() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_call_target");
    app.voice.call_target = Some("205".to_owned());
    app.voice.fail("Нет соединения".to_owned());
    assert_eq!(app.voice.panel_data("205", false).button_status, "Ошибка");
    assert_eq!(app.voice.panel_data("206", false).button_status, "Звонок");

    // Узел с выключенными звонками не набирается.
    app.voice.stop();
    app.voice.gemini_key.clear();
    app.voice.call_target = None;
    app.sidebar.set_node_config(
        "205",
        crate::app::sidebar::state::NodeAgentConfig {
            calls_off: true,
            ..Default::default()
        },
    );
    let mut target = crate::app::sidebar::model::SidebarTarget::poly();
    target.id = "205".to_owned();
    app.toggle_call(&target);
    assert!(app.voice.call_target.is_none());
    assert!(app.voice.panel_data("205", app.calls_off("205")).calls_off);
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove call test directory");
}

#[test]
fn whole_call_with_a_node_is_one_chat_session() {
    let mut state = crate::app::sidebar::SidebarState::default();
    assert!(state.append_call_turn("205", "call-a:1", "Как дела?", "Всё готово."));
    assert!(state.append_call_turn("205", "call-a:2", "А план?", "План на месте."));
    assert!(!state.append_call_turn("205", "call-a:2", "А план?", "План на месте."));
    assert_eq!(state.sessions["205"].len(), 1);
    assert_eq!(state.chats["205"].len(), 4);
    // Следующий звонок продолжает тот же разговор, новый начинает только кнопка.
    assert!(state.append_call_turn("205", "call-b:1", "Новый звонок", "Слушаю."));
    assert_eq!(state.sessions["205"].len(), 1);
    state.start_session("205");
    assert!(state.append_call_turn("205", "call-c:1", "О другом", "Слушаю."));
    assert_eq!(state.sessions["205"].len(), 2);
}

#[test]
fn call_opened_by_a_greeting_is_named_by_the_first_words_of_the_person() {
    let mut state = crate::app::sidebar::SidebarState::default();
    assert!(state.append_call_turn("205", "call-a:1", "", "Здравствуйте, это Склад."));
    assert_eq!(state.sessions["205"][0].title, "Новая сессия");
    assert!(state.append_call_turn("205", "call-a:2", "Сколько коробок?", "Сорок."));
    assert!(state.append_call_turn("205", "call-a:3", "А завтра?", "Пятьдесят."));
    assert_eq!(state.sessions["205"].len(), 1);
    assert_eq!(state.sessions["205"][0].title, "Сколько коробок?");
    assert_eq!(state.chats["205"].len(), 5);
}

#[test]
fn branch_history_stops_at_the_chosen_answer() {
    use crate::app::sidebar::{model::AGENT_ROOT_ID, state::MessageRole};
    use crate::app::test_support::test_app;
    let (mut app, directory) = test_app("branch_history");
    for (session, answer) in [("удачный", "good"), ("неудачный", "bad")] {
        app.sidebar.start_poly_session();
        for (role, text, event) in [
            (
                MessageRole::User,
                format!("Запрос, {session}"),
                format!("{answer}-question"),
            ),
            (
                MessageRole::Agent,
                format!("Ответ, {session}"),
                answer.to_owned(),
            ),
        ] {
            app.sidebar
                .append_message_once(AGENT_ROOT_ID, role, text, event);
        }
    }
    assert!(!app
        .sidebar
        .begin_branch(AGENT_ROOT_ID, "missing", "Повтори"));
    assert!(app
        .sidebar
        .begin_branch(AGENT_ROOT_ID, "good", "Повтори этот результат"));
    let history: Vec<String> = app
        .node_text_history(AGENT_ROOT_ID, true)
        .into_iter()
        .map(|message| message.text)
        .collect();
    assert_eq!(history.last().map(String::as_str), Some("Ответ, удачный"));
    assert!(!history.iter().any(|text| text.contains("неудачный")));

    let sessions = app.sidebar.chat_sessions(AGENT_ROOT_ID);
    let branch = sessions.last().unwrap();
    assert_eq!(branch.title, "Повтори этот результат");
    assert_eq!(branch.source.as_ref().unwrap().session_id, sessions[0].id);
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn written_part_of_the_answer_is_visible_only_in_its_chat() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_partial_answer");
    app.voice.events_path = directory.join("poly-events");
    app.voice.requests_path = directory.join("poly-requests");
    app.voice.text_request = Some(super::text_request::TextRequest::pending_for_tests(
        "active".to_owned(),
        "205".to_owned(),
        directory.join("active.result.json"),
    ));
    app.tick_voice();
    assert_eq!(app.voice.partial_answer("205"), None);

    // Так имя составляет `with_suffix` в `gemini_text.py`.
    let status = serde_json::json!({
        "mode": "gemini", "state": "speaking", "last_heard": "", "response": "Добрый",
        "error": "", "level": 0.0, "pid": 1, "updated_at": "",
    });
    std::fs::write(
        directory.join("active.result.status.json"),
        status.to_string(),
    )
    .unwrap();
    app.voice.last_read = None;
    app.tick_voice();
    assert_eq!(app.voice.partial_answer("205"), Some("Добрый"));
    assert_eq!(app.voice.partial_answer("206"), None);
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn poly_reads_files_of_this_talk_and_only_those_given_by_a_person() {
    use crate::app::chat_actions::attachment;
    use crate::app::sidebar::state::{MessageRole, SidebarMessage};
    let (mut app, directory) = crate::app::test_support::test_app("voice_files");
    let message = |session: &str, files: &[&str], source: Option<&str>| SidebarMessage {
        role: MessageRole::User,
        text: "Посмотри".to_owned(),
        time: String::new(),
        event_id: None,
        source_name: None,
        hop: 0,
        claude: None,
        result: None,
        session_id: Some(session.to_owned()),
        source_id: source.map(str::to_owned),
        widgets: files
            .iter()
            .map(|path| attachment(std::path::Path::new(path)))
            .collect(),
    };
    let talk = vec![
        message("прежний", &["C:/старое.pdf"], None),
        message("этот", &["C:/план.docx", "C:/фото.png"], None),
        message("этот", &["C:/чужое.txt"], Some("205")),
        message("этот", &["C:/фото.png"], None),
    ];
    app.sidebar.chats.insert("agent-poly".to_owned(), talk);
    let mut files = app.files_of_talk("agent-poly");
    files.sort();
    assert_eq!(files, ["C:/план.docx", "C:/фото.png"]);
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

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
    app.toggle_gemini_live();
    assert_eq!(app.voice.mode(), VoiceMode::GeminiLive);
    assert!(!app.voice.active());
    assert!(!app.voice.status.error.is_empty());
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove Gemini Live toggle test directory");
}

#[test]
fn panel_data_exposes_live_button_status() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_button_status");
    assert_eq!(app.voice.panel_data().button_status, "Выключена");
    assert_eq!(app.voice.text_model(), DEFAULT_TEXT_MODEL);
    app.voice.set_text_model(" custom-text-model ".to_owned());
    assert_eq!(app.voice.text_model(), "custom-text-model");
    app.voice.fail("Нет соединения".to_owned());
    assert_eq!(app.voice.panel_data().button_status, "Ошибка");
    assert!(app.voice.panel_data().status_title.contains("Gemini Live"));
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
fn poly_submit_adds_real_request_not_pending_stub() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_poly_submit");
    app.sidebar.composer = "Создай процесс Публикации".to_owned();
    app.voice.gemini_key.clear();
    app.submit_poly_text();
    assert!(app.sidebar.composer.is_empty());
    assert!(!app.sidebar.has_pending_replies());
    assert!(!app.voice.text_request_active());
    let messages = &app.sidebar.chats["agent-poly"];
    assert_eq!(messages.len(), 2);
    assert!(messages[0]
        .event_id
        .as_deref()
        .is_some_and(|id| id.ends_with(":user")));
    assert!(messages[1].text.contains("Не удалось выполнить поручение"));
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove Poly submit test directory");
}

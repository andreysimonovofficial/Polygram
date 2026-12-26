use crate::app::sidebar::state::NodeEntityKind;
use std::collections::BTreeSet;

use super::*;
use crate::app::sidebar::state::{NodeAgentConfig, SidebarSnapshot};

fn ask(state: &mut SidebarState, target: &str, text: &str) -> String {
    let event = unique_id("ask");
    assert!(state.append_message_once(target, MessageRole::User, text.to_owned(), event.clone()));
    state.session_of_event(target, &event).expect("session")
}

/// Человек нажал «Новая сессия» и написал.
fn ask_anew(state: &mut SidebarState, target: &str, text: &str) -> String {
    state.start_session(target);
    ask(state, target, text)
}

fn answer(state: &mut SidebarState, target: &str, session: &str, status: SessionStatus) {
    assert!(state.complete_session(
        target,
        session,
        "Ответ".to_owned(),
        unique_id("answer"),
        Vec::new(),
        status
    ));
}

fn make_human(state: &mut SidebarState, target: &str) {
    state.set_node_config(
        target,
        NodeAgentConfig {
            entity: NodeEntityKind::Human,
            model: String::new(),
            ..Default::default()
        },
    );
}

fn roundtrip(state: &SidebarState) -> SidebarState {
    let json = serde_json::to_string(&state.snapshot()).expect("snapshot JSON");
    let snapshot: SidebarSnapshot = serde_json::from_str(&json).expect("snapshot");
    let mut restored = SidebarState::default();
    assert!(!restored.restore(snapshot), "повторная миграция не нужна");
    restored
}

#[test]
fn conversation_continues_until_the_user_starts_a_new_session() {
    let mut state = SidebarState::default();
    let first = ask(&mut state, "205", "  Создай\n процесс  ");
    assert_eq!(
        state.session("205", &first).unwrap().status,
        SessionStatus::Running
    );
    answer(&mut state, "205", &first, SessionStatus::Done);
    assert_eq!(ask(&mut state, "205", "Уточнение"), first);
    assert_eq!(state.session("205", &first).unwrap().status, SessionStatus::Running);
    answer(&mut state, "205", &first, SessionStatus::Done);
    let second = ask_anew(&mut state, "205", &"длинный запрос ".repeat(20));
    assert_ne!(first, second);

    let session = state.session("205", &first).unwrap();
    assert_eq!(session.title, "Создай процесс");
    assert_eq!(session.initiator, SessionInitiator::User);
    assert!(!session.started.is_empty() && session.finished.is_some());
    let long = &state.session("205", &second).unwrap().title;
    assert!(long.ends_with('…') && long.chars().count() <= TITLE_LIMIT + 1);
    let of_first = state.chats["205"]
        .iter()
        .filter(|message| message.session_id.as_deref() == Some(&first))
        .count();
    assert_eq!(of_first, 4);
}

#[test]
fn done_session_is_archived_only_after_the_next_one_finishes() {
    let mut state = SidebarState::default();
    let first = ask(&mut state, "205", "Первый");
    answer(&mut state, "205", &first, SessionStatus::Done);
    let second = ask_anew(&mut state, "205", "Второй");
    assert!(!state.session("205", &first).unwrap().archived);
    answer(&mut state, "205", &second, SessionStatus::Done);
    assert!(state.session("205", &first).unwrap().archived);
    assert!(!state.session("205", &second).unwrap().archived);
    assert_eq!(state.chats["205"].len(), 4, "сообщения не удаляются");
}

#[test]
fn errors_and_waiting_sessions_are_never_archived_automatically() {
    let mut state = SidebarState::default();
    let failed = ask(&mut state, "205", "Сломается");
    answer(&mut state, "205", &failed, SessionStatus::Error);
    make_human(&mut state, "205");
    let waiting = ask(&mut state, "205", "Вопрос человеку");
    let last = ask(&mut state, "205", "Второй вопрос");
    answer(&mut state, "205", &last, SessionStatus::Done);
    assert!(!state.session("205", &failed).unwrap().archived);
    assert!(!state.session("205", &waiting).unwrap().archived);
    assert_eq!(
        state.session("205", &waiting).unwrap().status,
        SessionStatus::AwaitingHuman
    );
}

#[test]
fn restored_session_stays_out_of_archive() {
    let mut state = SidebarState::default();
    for text in ["Первый", "Второй"] {
        let id = ask_anew(&mut state, "205", text);
        answer(&mut state, "205", &id, SessionStatus::Done);
    }
    let first = state.chat_sessions("205")[0].id.clone();
    state.restore_session("205", &first);
    let third = ask_anew(&mut state, "205", "Третий");
    answer(&mut state, "205", &third, SessionStatus::Done);
    assert!(!state.session("205", &first).unwrap().archived);
    assert!(state.chat_sessions("205")[1].archived);
}

#[test]
fn writing_in_an_opened_old_session_continues_it_and_returns_it_from_archive() {
    let mut state = SidebarState::default();
    let first = ask(&mut state, "205", "Первый");
    answer(&mut state, "205", &first, SessionStatus::Done);
    let second = ask_anew(&mut state, "205", "Второй");
    answer(&mut state, "205", &second, SessionStatus::Done);
    state.view_session("205", &first);
    assert_eq!(state.shown_session("205").unwrap().id, first);
    assert!(state.session("205", &first).unwrap().archived);
    let before = state.session("205", &second).cloned();
    assert_eq!(ask(&mut state, "205", "Третий"), first);
    assert_eq!(state.shown_session("205").unwrap().id, first);
    assert!(!state.session("205", &first).unwrap().archived);
    assert_eq!(state.session("205", &second).cloned(), before);
}

#[test]
fn notice_and_task_do_not_break_the_conversation() {
    let mut state = SidebarState::default();
    let first = ask(&mut state, "205", "Первый");
    answer(&mut state, "205", &first, SessionStatus::Done);
    state.append_message_once("205", MessageRole::Agent, "Пауза".to_owned(), "n1".to_owned());
    state.append_routed_message_once("205", "1", "Отдел", "Задача".to_owned(), "t1".to_owned(), Vec::new(), 1);
    let task = state.session_of_event("205", "t1").unwrap();
    answer(&mut state, "205", &task, SessionStatus::Done);
    assert!(!state.session("205", &first).unwrap().archived, "открытый разговор не уходит в архив");
    assert_eq!(ask(&mut state, "205", "Продолжим"), first);
    // Человеку, который отвечает сам, каждый вопрос приходит отдельно.
    make_human(&mut state, "206");
    let question = ask(&mut state, "206", "Вопрос");
    assert_ne!(ask(&mut state, "206", "Другой"), question);
}

#[test]
fn another_agent_does_not_interrupt_reading_an_old_session() {
    let mut state = SidebarState::default();
    let first = ask(&mut state, "205", "Первый");
    answer(&mut state, "205", &first, SessionStatus::Done);
    let second = ask_anew(&mut state, "205", "Второй");
    answer(&mut state, "205", &second, SessionStatus::Done);
    state.view_session("205", &first);
    state.append_routed_message_once(
        "205",
        "1",
        "Отдел",
        "Задача".to_owned(),
        "route".to_owned(),
        Vec::new(),
        1,
    );
    assert_eq!(state.shown_session("205").unwrap().id, first);
    assert_eq!(
        state.chat_sessions("205")[2].initiator,
        SessionInitiator::Node {
            name: "Отдел".to_owned()
        }
    );
}

#[test]
fn notices_share_a_service_session_and_never_enter_finished_cycles() {
    let mut state = SidebarState::default();
    let first = ask(&mut state, "205", "Первый");
    answer(&mut state, "205", &first, SessionStatus::Done);
    for id in ["n1", "n2"] {
        state.append_message_once("205", MessageRole::Agent, "Пауза".to_owned(), id.to_owned());
    }
    assert_eq!(state.chat_sessions("205").len(), 2);
    let service = &state.chat_sessions("205")[1];
    assert_eq!(service.initiator, SessionInitiator::System);
    assert_eq!(service.status, SessionStatus::Done);
    assert!(!state.session("205", &first).unwrap().archived);
    assert_eq!(
        state.session_of_event("205", "n2"),
        Some(service.id.clone())
    );

    state.remove_message("205", "n1");
    assert_eq!(state.chat_sessions("205").len(), 2);
    state.remove_message("205", "n2");
    assert_eq!(state.chat_sessions("205").len(), 1);
}

#[test]
fn production_session_links_to_the_producer_cycle() {
    let mut state = SidebarState::default();
    state.begin_production_session("mine", "run-000001", None);
    let mined = state.running_production_session("mine").unwrap();
    state.finish_session("mine", &mined, SessionStatus::Done);
    state.begin_production_session("pack", "run-000001", Some("mine"));
    let packed = state.running_production_session("pack").unwrap();
    let session = state.session("pack", &packed).unwrap();
    assert_eq!(session.initiator, SessionInitiator::Production);
    assert_eq!(session.source.as_ref().unwrap().session_id, mined);
}

#[test]
fn sessions_archive_and_view_survive_restart_and_running_becomes_error() {
    let mut state = SidebarState::default();
    let first = ask(&mut state, "205", "Первый");
    answer(&mut state, "205", &first, SessionStatus::Done);
    let second = ask_anew(&mut state, "205", "Второй");
    answer(&mut state, "205", &second, SessionStatus::Done);
    let hanging = ask_anew(&mut state, "205", "Прерванный");
    state.view_session("205", &first);
    state.begin_production_session("alive", "run-1", None);
    state.begin_production_session("dead", "run-2", None);

    let mut restored = roundtrip(&state);
    assert!(restored.interrupt_running_sessions(&BTreeSet::from(["alive".to_owned()]), &[]));
    assert!(restored.session("205", &first).unwrap().archived);
    assert_eq!(restored.shown_session("205").unwrap().id, first);
    let interrupted = restored.session("205", &hanging).unwrap();
    assert_eq!(interrupted.status, SessionStatus::Error);
    assert!(interrupted.finished.is_some());
    assert!(restored.running_production_session("alive").is_some());
    assert!(restored.running_production_session("dead").is_none());
    assert!(!restored.interrupt_running_sessions(&BTreeSet::from(["alive".to_owned()]), &[]));
}

#[test]
fn legacy_chat_moves_to_one_archived_session_without_losing_messages() {
    let json = r#"{"chats":{
        "agent-poly":[{"role":"user","text":"Старый вопрос","time":"сейчас"},
                      {"role":"agent","text":"Старый ответ","time":"сейчас"}],
        "205":[{"role":"user","text":"Ждёт ответа","time":"сейчас"}]},
        "node_configs":{"205":{"entity":"human","model":""}}}"#;
    let snapshot: SidebarSnapshot = serde_json::from_str(json).unwrap();
    assert!(snapshot.needs_session_migration());
    let mut state = SidebarState::default();
    assert!(state.restore(snapshot));

    let legacy = &state.chat_sessions(AGENT_ROOT_ID)[0];
    assert_eq!(legacy.title, LEGACY_TITLE);
    assert!(legacy.archived);
    let messages = &state.chats[AGENT_ROOT_ID];
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].text, "Старый вопрос");
    assert!(messages
        .iter()
        .all(|message| message.session_id.as_deref() == Some(legacy.id.as_str())));
    // Неотвеченный вопрос человеку остаётся на виду.
    assert!(!state.chat_sessions("205")[0].archived);
    assert!(state.awaiting_human_reply("205"));
    assert!(!state.snapshot().needs_session_migration());
    roundtrip(&state);
}

#[test]
fn empty_answer_still_closes_the_cycle_and_repeated_event_changes_nothing() {
    let mut state = SidebarState::default();
    let id = ask(&mut state, "205", "Запрос");
    let finish = |state: &mut SidebarState, text: &str, status| {
        state.complete_session(
            "205",
            &id,
            text.to_owned(),
            "same-event".to_owned(),
            Vec::new(),
            status,
        )
    };
    assert!(finish(&mut state, "", SessionStatus::Done));
    assert_eq!(
        state.session("205", &id).unwrap().status,
        SessionStatus::Done
    );
    assert!(finish(&mut state, "Поздний ответ", SessionStatus::Done));
    assert!(!finish(&mut state, "Поздний ответ", SessionStatus::Error));
    assert_eq!(
        state.session("205", &id).unwrap().status,
        SessionStatus::Done
    );
}

fn poly_turn(state: &mut SidebarState, id: &str, text: &str) {
    assert!(state.append_voice_turn(id, text, "Ответ", ""));
}

#[test]
fn poly_session_continues_until_the_user_starts_a_new_one() {
    let mut state = SidebarState::default();
    poly_turn(&mut state, "t1", "Первый");
    ask(&mut state, AGENT_ROOT_ID, "Второй");
    assert_eq!(state.chat_sessions(AGENT_ROOT_ID).len(), 1);
    assert_eq!(state.chat_sessions(AGENT_ROOT_ID)[0].title, "Первый");

    state.start_poly_session();
    state.start_poly_session();
    let sessions = state.chat_sessions(AGENT_ROOT_ID);
    assert_eq!(sessions.len(), 2, "пустая сессия не размножается");
    assert_eq!(sessions[1].title, NEW_TITLE);
    assert_eq!(sessions[1].status, SessionStatus::Done);

    poly_turn(&mut state, "t2", "Другая тема");
    assert_eq!(state.chat_sessions(AGENT_ROOT_ID).len(), 2);
    let shown = state.shown_session(AGENT_ROOT_ID).unwrap();
    assert_eq!(shown.title, "Другая тема");
    assert_eq!(shown.initiator, SessionInitiator::Voice);
}

#[test]
fn writing_in_an_opened_poly_session_continues_it_and_returns_it_from_archive() {
    let mut state = SidebarState::default();
    poly_turn(&mut state, "t1", "Первый");
    let first = state.shown_session(AGENT_ROOT_ID).unwrap().id.clone();
    state.start_poly_session();
    poly_turn(&mut state, "t2", "Второй");
    let second = state.shown_session(AGENT_ROOT_ID).unwrap().id.clone();
    assert!(state.session(AGENT_ROOT_ID, &first).unwrap().archived);

    state.view_session(AGENT_ROOT_ID, &first);
    poly_turn(&mut state, "t3", "Продолжаем");
    assert_eq!(state.chat_sessions(AGENT_ROOT_ID).len(), 2);
    assert_eq!(state.shown_session(AGENT_ROOT_ID).unwrap().id, first);
    assert!(!state.session(AGENT_ROOT_ID, &first).unwrap().archived);
    assert!(state.session(AGENT_ROOT_ID, &second).unwrap().archived);
    assert_eq!(
        state.session_of_event(AGENT_ROOT_ID, "t3:agent"),
        Some(first)
    );
}

#[test]
fn employees_and_notices_never_start_a_poly_session() {
    let mut state = SidebarState::default();
    poly_turn(&mut state, "t1", "Первый");
    let route = |state: &mut SidebarState| {
        state.append_routed_message_once(
            AGENT_ROOT_ID,
            "205",
            "Процесс",
            "Отчёт".to_owned(),
            "route".to_owned(),
            Vec::new(),
            1,
        )
    };
    assert!(route(&mut state));
    state.append_message_once(
        AGENT_ROOT_ID,
        MessageRole::Agent,
        "Результат подтверждён".to_owned(),
        "notice".to_owned(),
    );
    let sessions = state.chat_sessions(AGENT_ROOT_ID);
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].status, SessionStatus::Done);
    assert_eq!(state.chats[AGENT_ROOT_ID].len(), 4);
}

#[test]
fn session_number_is_stable_and_old_files_are_numbered_in_order() {
    let mut state = SidebarState::default();
    let first = ask(&mut state, AGENT_ROOT_ID, "Первый");
    answer(&mut state, AGENT_ROOT_ID, &first, SessionStatus::Done);
    state.start_poly_session();
    let second = ask(&mut state, AGENT_ROOT_ID, "Второй");
    answer(&mut state, AGENT_ROOT_ID, &second, SessionStatus::Done);
    // Продолженная сессия переходит в конец списка, но остаётся «Сессией 1».
    state.view_session(AGENT_ROOT_ID, &first);
    ask(&mut state, AGENT_ROOT_ID, "Ещё");
    let numbers = |state: &SidebarState| -> Vec<u32> {
        state
            .chat_sessions(AGENT_ROOT_ID)
            .iter()
            .map(|session| session.number)
            .collect()
    };
    assert_eq!(numbers(&state), [2, 1]);
    assert_eq!(
        state.session(AGENT_ROOT_ID, &first).unwrap().label(),
        "Сессия 1"
    );
    let restored = roundtrip(&state);
    assert_eq!(numbers(&restored), [2, 1]);

    let mut snapshot = state.snapshot();
    for session in snapshot.sessions.get_mut(AGENT_ROOT_ID).unwrap() {
        session.number = 0;
    }
    let mut old = SidebarState::default();
    assert!(!old.restore(snapshot));
    assert_eq!(numbers(&old), [1, 2]);
    old.start_poly_session();
    assert_eq!(numbers(&old), [1, 2, 3]);
}

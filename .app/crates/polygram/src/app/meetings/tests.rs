use super::call::{beginning, Call, Report};
use super::talk::{lead, without_name, Lead, Person};
use super::*;
use crate::app::sidebar::state::{ChatAction, ChatActionKind, NodeAgentConfig};
use crate::app::test_support::test_app;
use polygram_core::{Command, NodeKind};

/// Предприятие с Маркетингом (2), Продажами (3) и Юристом (4), последний — человек.
fn company(name: &str) -> (PolygramApp, std::path::PathBuf) {
    let (mut app, directory) = test_app(name);
    for (id, name, parent) in [
        ("1", "Альфа", None),
        ("2", "Маркетинг", Some("1")),
        ("3", "Продажи", Some("1")),
        ("4", "Юрист", Some("1")),
    ] {
        app.apply_cmd(Command::AddObject {
            id: Some(id.to_owned()),
            name: name.to_owned(),
            kind: if parent.is_none() {
                NodeKind::Department
            } else {
                NodeKind::Process
            },
            author: None,
            at: Some([0, 0]),
            parent: parent.map(str::to_owned),
            direction: None,
            icon: None,
            description: None,
        });
    }
    app.voice.forget_key();
    app.sidebar.node_configs.clear();
    app.sidebar.set_node_config(
        "4",
        NodeAgentConfig {
            entity: NodeEntityKind::Human,
            ..Default::default()
        },
    );
    (app, directory)
}

fn meet(app: &mut PolygramApp, members: &[&str], chair: &str) -> String {
    app.sidebar.meeting_draft = Some(Draft {
        id: None,
        topic: " Бюджет  на январь ".to_owned(),
        description: "Распределить деньги.".to_owned(),
        search: String::new(),
        members: members.iter().map(|id| (*id).to_owned()).collect(),
        chair: chair.to_owned(),
    });
    app.save_draft();
    app.sidebar.selected_tree.clone().expect("meeting is open")
}

fn turn(app: &PolygramApp, id: &str) -> Option<Turn> {
    app.sidebar.meetings[id].round.as_ref()?.turn.clone()
}

/// Двигает обсуждение до следующего говорящего и отвечает за него.
fn reply(app: &mut PolygramApp, id: &str, text: &str) -> (String, Part, String) {
    reply_with(app, id, |_| text)
}

fn reply_with<'a>(
    app: &mut PolygramApp,
    id: &str,
    text: impl Fn(Part) -> &'a str,
) -> (String, Part, String) {
    app.move_on(id);
    let turn = turn(app, id).expect("someone speaks");
    let text = text(turn.part);
    let seat = app.sidebar.meetings[id].seats[&turn.node].clone();
    let asked = app.sidebar.chats[&turn.node]
        .iter()
        .rfind(|line| line.event_id.as_deref() == Some(&turn.asked))
        .unwrap()
        .text
        .clone();
    if let Some(session) = app
        .sidebar
        .sessions
        .get_mut(&turn.node)
        .unwrap()
        .iter_mut()
        .find(|session| session.id == seat.session)
    {
        session.status = SessionStatus::Running;
        session.open_cycles.clear();
    }
    app.sidebar.complete_session(
        &turn.node,
        &seat.session,
        text.to_owned(),
        unique_id("answer"),
        Vec::new(),
        SessionStatus::Done,
    );
    assert!(app.move_on(id));
    (turn.node, turn.part, asked)
}

fn lines(app: &PolygramApp, id: &str) -> Vec<(String, LineKind, String)> {
    app.sidebar.meetings[id]
        .messages
        .iter()
        .map(|line| (line.name.clone(), line.kind, line.text.clone()))
        .collect()
}

#[test]
fn participants_argue_and_the_chair_sums_up() {
    let (mut app, directory) = company("meeting_argue");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    assert_eq!(app.sidebar.meetings[&id].topic, "Бюджет на январь");
    app.say_in_meeting(&id, "Куда вложить деньги?", None);

    let (node, part, asked) = reply(&mut app, &id, "Маркетинг: В рекламу.");
    assert_eq!((node.as_str(), part), ("2", Part::Speak));
    assert!(asked.contains("Куда вложить деньги?") && asked.contains("«Продажи»"));
    let (node, _, asked) = reply(&mut app, &id, "Не согласны, нужны менеджеры.");
    assert_eq!(node, "3");
    assert!(
        asked.contains("Маркетинг: В рекламу."),
        "участники слышат друг друга"
    );
    let (node, part, asked) = reply(
        &mut app,
        &id,
        "Спор о рекламе. Маркетинг, Ваше слово.\nСЛОВО: #2",
    );
    assert_eq!((node.as_str(), part), (AGENT_ROOT_ID, Part::Lead));
    assert!(asked.contains("- «Маркетинг» #2"));
    let (node, _, asked) = reply(&mut app, &id, "Согласны на половину.");
    assert_eq!(node, "2");
    assert!(
        asked.contains("нужны менеджеры") && !asked.contains("В рекламу."),
        "повторно приходит только новое"
    );
    reply(&mut app, &id, "ИТОГ\nДелим пополам.");

    let said = lines(&app, &id);
    assert_eq!(
        said[1],
        (
            "Маркетинг".to_owned(),
            LineKind::Speech,
            "В рекламу.".to_owned()
        )
    );
    assert_eq!(said[3].2, "Спор о рекламе. Маркетинг, Ваше слово.");
    assert_eq!(
        said.last().unwrap(),
        &(
            "Поли".to_owned(),
            LineKind::Summary,
            "Делим пополам.".to_owned()
        )
    );
    assert!(app.sidebar.meetings[&id].round.is_none());
    assert_eq!(app.meetings.news, [id]);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn the_talk_ends_with_a_summary_after_twelve_replies() {
    let (mut app, directory) = company("meeting_limit");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Вопрос", None);
    let mut spoken = 0;
    while app.sidebar.meetings[&id].round.is_some() {
        let words = |part| {
            if part == Part::Speak {
                "Мнение"
            } else {
                "Продолжаем.\nСЛОВО: #3"
            }
        };
        let (_, part, _) = reply_with(&mut app, &id, words);
        spoken += usize::from(part == Part::Speak);
        assert!(spoken <= MAX_REPLIES);
    }
    assert_eq!(spoken, MAX_REPLIES);
    assert_eq!(lines(&app, &id).last().unwrap().1, LineKind::Summary);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn without_a_chair_everyone_answers_once_and_one_may_be_asked_alone() {
    let (mut app, directory) = company("meeting_solo");
    let id = meet(&mut app, &["2", "3"], "");
    app.say_in_meeting(&id, "Вопрос", None);
    assert_eq!(reply(&mut app, &id, "Раз").0, "2");
    assert_eq!(reply(&mut app, &id, "Два").0, "3");
    app.move_on(&id);
    assert!(app.sidebar.meetings[&id].round.is_none());
    app.say_in_meeting(&id, "Только Продажам", Some("3"));
    assert_eq!(reply(&mut app, &id, "Три").0, "3");
    app.move_on(&id);
    assert!(app.sidebar.meetings[&id].round.is_none());
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_person_answers_later_and_the_talk_goes_on() {
    let (mut app, directory) = company("meeting_person");
    let id = meet(&mut app, &["2", "3", "4"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Вопрос", None);
    assert!(app.sidebar.meetings[&id].waits_for("4"));
    for text in ["Раз", "Два", "ИТОГ\nРешили без Юриста."] {
        assert_ne!(
            reply(&mut app, &id, text).0,
            "4",
            "за человека агент не отвечает"
        );
    }
    app.answer_for_person(&id, "4", "Договор готов");
    assert!(!app.sidebar.meetings[&id].waits_for("4"));
    let (node, part, asked) = reply(&mut app, &id, "ИТОГ\nДоговор готов.");
    assert_eq!((node.as_str(), part), (AGENT_ROOT_ID, Part::Lead));
    assert!(asked.contains("Юрист (сотрудник, комментарий): Договор готов"));
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn the_chair_waits_for_a_person_whose_word_is_needed() {
    let (mut app, directory) = company("meeting_wait");
    // Узел с ролью «Я» тоже отвечает сам.
    app.sidebar.set_node_config(
        "4",
        NodeAgentConfig {
            entity: NodeEntityKind::Me,
            ..Default::default()
        },
    );
    let id = meet(&mut app, &["2", "3", "4"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Можно подписывать?", None);
    assert!(app.sidebar.meetings[&id].waits_for("4"));
    reply(&mut app, &id, "Данных нет.");
    reply(&mut app, &id, "Возражаю.");
    let (_, _, asked) = reply(&mut app, &id, "Юрист, без Вас не решить.\nСЛОВО: #4");
    assert!(
        asked.contains("Ещё не ответили люди: «Юрист»") && asked.contains("- «Юрист» #4 (человек)")
    );
    assert!(app.sidebar.meetings[&id].round.is_none() && app.sidebar.meetings[&id].waits_for("4"));
    app.answer_for_person(&id, "4", "Можно");
    assert_eq!(
        reply(&mut app, &id, "ИТОГ\nПредлагаем подписать.").1,
        Part::Lead
    );
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_forgotten_command_is_not_a_summary() {
    let (mut app, directory) = company("meeting_unclear");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Сколько заявок собрать?", None);
    reply(&mut app, &id, "Двадцать.");
    reply(&mut app, &id, "Пять уже есть.");
    assert_eq!(
        reply(&mut app, &id, "Есть спор, входят ли пять в план.").1,
        Part::Lead
    );
    assert!(
        app.sidebar.meetings[&id].proposal().is_none(),
        "утверждать ещё нечего"
    );
    let (_, part, asked) = reply(&mut app, &id, "Предлагаем собрать двадцать.");
    assert!(part == Part::Sum && asked.contains("подведи итог"));
    assert!(
        app.sidebar.meetings[&id].proposal().is_some() && app.sidebar.meetings[&id].round.is_none()
    );
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn numbers_come_from_the_map_and_one_question_shows_its_addressee() {
    let (mut app, directory) = company("meeting_facts");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Сколько заявок?", None);
    let (_, _, asked) = reply(&mut app, &id, "Данных нет.");
    assert!(
        asked.contains("ДАННЫЕ КАРТЫ")
            && asked.contains("«Продажи» #3")
            && asked.contains("показателей нет, данных нет")
    );
    assert!(asked.contains("О чём: Распределить деньги."));
    app.say_in_meeting(&id, "О чём мы говорили?", Some("2"));
    assert_eq!(app.sidebar.meetings[&id].messages.last().unwrap().to, "2");
    let (node, _, asked) = reply(&mut app, &id, "О заявках.");
    assert_eq!(node, "2");
    assert!(
        asked.contains("Сколько заявок?") && asked.contains("Маркетинг: Данных нет."),
        "весь разговор: {asked}"
    );
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn the_chair_changes_until_someone_speaks_and_a_node_joins() {
    let (mut app, directory) = company("meeting_chair");
    let id = meet(&mut app, &["2"], AGENT_ROOT_ID);
    app.invite(&id, "3");
    assert_eq!(app.sidebar.meetings[&id].members, ["2", "3"]);
    app.set_chair(&id, "3".to_owned());
    assert_eq!(app.sidebar.meetings[&id].chair, "3");
    app.say_in_meeting(&id, "Вопрос", None);
    reply(&mut app, &id, "Раз");
    app.set_chair(&id, String::new());
    assert_eq!(app.sidebar.meetings[&id].chair, "3", "разговор уже идёт");
    assert_eq!(talk::visible("Спор о цене.\nСЛОВО: #3"), "Спор о цене.");
    assert_eq!(
        (talk::visible("ИТОГ\nПредлагаем"), talk::visible("ИТО")),
        ("Предлагаем".to_owned(), String::new())
    );
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn new_words_interrupt_the_speaker_and_a_failure_does_not_stop_the_talk() {
    let (mut app, directory) = company("meeting_interrupt");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Первый", None);
    app.move_on(&id);
    let before = turn(&app, &id).unwrap();
    app.say_in_meeting(&id, "Второй", None);
    assert!(turn(&app, &id).is_none());
    let seat = app.sidebar.meetings[&id].seats[&before.node].clone();
    assert!(!app
        .sidebar
        .session("2", &seat.session)
        .unwrap()
        .status
        .is_open());
    app.move_on(&id);
    // Ключа нет: участник не ответил, слово переходит дальше.
    if app
        .sidebar
        .session("2", &seat.session)
        .unwrap()
        .status
        .is_open()
    {
        app.stop_session("2", &seat.session);
    }
    app.move_on(&id);
    assert_eq!(lines(&app, &id).last().unwrap().1, LineKind::Failed);
    assert_eq!(reply(&mut app, &id, "Отвечаю").0, "3");
    app.stop_round(&id);
    assert!(app.sidebar.meetings[&id].round.is_none());
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn meeting_words_stay_out_of_the_personal_chat() {
    let (mut app, directory) = company("meeting_chat");
    app.sidebar.append_message_once(
        "2",
        MessageRole::User,
        "Личное".to_owned(),
        "own".to_owned(),
    );
    let own = app.sidebar.session_of_event("2", "own").unwrap();
    app.sidebar.complete_session(
        "2",
        &own,
        "Ответ".to_owned(),
        "own-answer".to_owned(),
        Vec::new(),
        SessionStatus::Done,
    );
    let id = meet(&mut app, &["2"], "");
    app.say_in_meeting(&id, "Вопрос", None);
    reply(&mut app, &id, "Ответ Совещанию");
    assert_eq!(app.sidebar.shown_session("2").unwrap().id, own);
    assert!(!app.sidebar.session("2", &own).unwrap().archived);
    app.sidebar
        .append_message_once("2", MessageRole::User, "Ещё".to_owned(), "own-2".to_owned());
    assert_eq!(app.sidebar.session_of_event("2", "own-2").unwrap(), own);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn members_change_during_the_talk_and_too_many_agents_are_refused() {
    let (mut app, directory) = company("meeting_members");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Вопрос", None);
    app.move_on(&id);
    app.sidebar.pick_meeting(Some(&id));
    app.sidebar
        .meeting_draft
        .as_mut()
        .unwrap()
        .members
        .retain(|node| node != "2");
    app.save_draft();
    assert!(turn(&app, &id).is_none(), "говорящего убрали");
    app.move_on(&id);
    assert_eq!(turn(&app, &id).unwrap().node, "3");
    let crowd = Draft {
        members: vec!["2".to_owned(); MAX_REPLIES + 1],
        ..Draft::default()
    };
    assert!(app.draft_refusal(&crowd).is_some());
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_meeting_reaches_the_other_computer_without_its_queue() {
    let (mut app, directory) = company("meeting_map");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Вопрос", None);
    let json = serde_json::to_string(&app.sidebar.snapshot()).unwrap();
    let mut restored = SidebarState::default();
    restored.restore(serde_json::from_str(&json).unwrap());
    assert_eq!(
        restored.meetings, app.sidebar.meetings,
        "после перезапуска обсуждение продолжается"
    );
    let doc = crate::app::shared_map::capture_on(&app, "ДОМ");
    let shared = &doc[&format!("meeting/{id}")];
    assert_eq!(shared["device"], "ДОМ");
    assert!(shared.get("round").is_none());
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn the_chair_is_understood_or_the_talk_ends() {
    let person = |id: &str, name: &str| Person {
        id: id.to_owned(),
        name: name.to_owned(),
        human: false,
    };
    let people = [person("2", "Маркетинг"), person("3", "Продажи")];
    let choice: Vec<&Person> = people.iter().collect();
    let word = |text: &str, id: &str| Lead::Word(text.to_owned(), id.to_owned());
    assert_eq!(
        lead("Спор о цене.\n**СЛОВО: #3**", &choice),
        word("Спор о цене.", "3")
    );
    assert_eq!(lead("Спор. СЛОВО: Маркетинг", &choice), word("Спор.", "2"));
    assert_eq!(
        lead("**ИТОГ**\nРешили.\n- Раз", &choice),
        Lead::Summary("Решили.\n- Раз".to_owned())
    );
    assert_eq!(
        lead("Итог: решили.", &choice),
        Lead::Summary("решили.".to_owned())
    );
    assert_eq!(
        lead("Все согласны.\nСЛОВО: #99", &choice),
        Lead::Unclear("Все согласны.".to_owned())
    );
    assert_eq!(without_name("**Продажи:** Да", "Продажи"), "Да");
    assert_eq!(without_name("Продажи растут", "Продажи"), "Продажи растут");
}

#[test]
fn a_voice_belongs_to_the_node_forever() {
    let (mut app, directory) = company("meeting_voice");
    let (first, second) = (app.voice_of("2"), app.voice_of("3"));
    assert_ne!(first, second);
    assert!(
        app.voice_title("2").starts_with("мужской") && app.voice_title("3").starts_with("женский")
    );
    assert_eq!((app.voice_of("2"), app.voice_of("3")), (first, second));
    assert_eq!(app.voice_title(AGENT_ROOT_ID), "женский, тёплый");
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn everyone_introduces_themselves_in_a_call_and_answers_by_name() {
    let (mut app, directory) = company("meeting_call");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.open_meeting_call(
        &id,
        Call::new(&id, None, None, directory.join("meeting.json")),
    );
    assert!(lines(&app, &id)[0].2.starts_with("Поли, веду Совещание"));
    let (node, _, asked) = reply(&mut app, &id, "Маркетинг, у нас вопрос по CPA.");
    assert_eq!(node, "2");
    assert!(asked.contains("начни с представления") && asked.contains("звонок"));
    assert!(!app.move_on(&id), "две реплики уже ждут озвучивания");
    let done = app.sidebar.meetings[&id].messages[0].id.clone();
    let report = serde_json::json!({ "state": "listening", "done": [done], "heard": ["Продажи, сколько сделок?"] });
    std::fs::write(directory.join("meeting.json"), report.to_string()).unwrap();
    app.tick_meeting_call();
    assert_eq!(
        lines(&app, &id).last().unwrap().2,
        "Продажи, сколько сделок?"
    );
    let (node, _, asked) = reply(&mut app, &id, "Десять.");
    assert_eq!(node, "3", "спросили только Продажи");
    assert!(asked.contains("начни с представления"));
    app.move_on(&id);
    assert!(app.sidebar.meetings[&id].round.is_none());
    app.end_meeting_call();
    assert!(app.meetings.call.is_none());
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn silence_in_a_call_is_explained_and_the_first_phrase_does_not_wait() {
    let (mut app, directory) = company("meeting_wait");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    let report = directory.join("meeting.json");
    app.open_meeting_call(&id, Call::new(&id, None, None, report.clone()));
    let heard = serde_json::json!({ "state": "listening", "heard": ["Что с бюджетом?"] });
    std::fs::write(&report, heard.to_string()).unwrap();
    app.tick_meeting_call();
    let call = app.meetings.call.as_ref().unwrap();
    assert_eq!(
        call.spoken(),
        [(AGENT_ROOT_ID, "Слышу Вас, сейчас ответим.")]
    );
    assert_eq!(
        lines(&app, &id).last().unwrap().2,
        "Что с бюджетом?",
        "ожидание в разговор не записано"
    );
    let call = app.meetings.call.as_mut().unwrap();
    assert_eq!(
        call.silent_for(60),
        Some("Готовим ответ, ещё несколько секунд.")
    );
    assert_eq!(call.silent_for(5), None, "вторая фраза ждёт дольше");
    assert_eq!(
        call.silent_for(60),
        Some("Ещё немного, ответ уже готовится.")
    );
    assert_eq!(call.silent_for(600), None, "третьей не бывает");

    let start = "По Складу на карте двенадцать из двадцати.";
    assert_eq!(beginning(&format!("{start} Не хвата")), Some(start));
    assert_eq!(beginning(start), None, "фраза может продолжиться");
    assert_eq!(beginning("Да. Не хвата"), None);
    app.meetings.call.as_mut().unwrap().begin("word-1", start);
    assert_eq!(
        app.unspoken("word-1", &format!("{start} Не хватает восьми."))
            .trim(),
        "Не хватает восьми."
    );
    assert_eq!(app.unspoken("word-1", "Другой ответ."), "Другой ответ.");
    assert_eq!(app.unspoken("word-2", start), start);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_report_of_an_older_helper_is_readable() {
    let report: Report =
        serde_json::from_str(r#"{"state":"error","notice":"Микрофон недоступен"}"#).unwrap();
    assert_eq!(
        (report.state.as_str(), report.notice.as_str()),
        ("error", "Микрофон недоступен")
    );
}

#[test]
fn a_summary_becomes_a_decision_when_approved() {
    let (mut app, directory) = company("meeting_approve");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Что делаем?", None);
    let summary = |part| {
        if part == Part::Lead {
            "ИТОГ\nМаркетинг запускает рекламу до 15 января. Утверждаете?"
        } else {
            "Мнение."
        }
    };
    reply_with(&mut app, &id, summary);
    reply_with(&mut app, &id, summary);
    let (_, _, asked) = reply_with(&mut app, &id, summary);
    assert!(
        asked.contains("кто что сделает и к какому сроку"),
        "{asked}"
    );
    let line = app.sidebar.meetings[&id].proposal().unwrap().clone();
    assert_eq!(
        line.text,
        "Маркетинг запускает рекламу до 15 января. Утверждаете?"
    );
    app.approve_summary(&id, &line.id, "Анна").unwrap();
    app.approve_summary(&id, &line.id, "Другой").unwrap();
    assert_eq!(
        app.sidebar.meetings[&id].messages.last().unwrap().approved,
        "Анна"
    );
    assert!(app.sidebar.meetings[&id].proposal().is_none());

    // На автопилоте Поли итог не ждёт человека.
    app.set_autopilot(AGENT_ROOT_ID, true);
    app.say_in_meeting(&id, "А ещё?", None);
    for _ in 0..3 {
        reply_with(&mut app, &id, |part| {
            if part == Part::Lead {
                "ИТОГ\nНужен склад."
            } else {
                "Мнение."
            }
        });
    }
    assert_eq!(
        app.sidebar.meetings[&id].messages.last().unwrap().approved,
        "Поли на автопилоте"
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

/// Длинное слово, таблица или имя участника не раздвигают панель: карта рядом остаётся на месте.
#[test]
fn a_meeting_keeps_the_width_of_its_panel() {
    let (mut app, directory) = company("meeting_width");
    app.apply_cmd(Command::RenameObject {
        object: "2".to_owned(),
        name: "Маркетинг и продвижение на рынках Восточной Европы и Центральной Азии".to_owned(),
    });
    let id = meet(&mut app, &["2", "3", "4"], "2");
    let long = format!(
        "Смета лежит здесь: https://example.com/{}\n\n| Статья расходов | Январь | Февраль | Март | Апрель | Комментарий отдела |\n|---|---|---|---|---|---|\n| Реклама в поиске | 120 000 | 130 000 | 140 000 | 150 000 | Согласовать с продажами до пятницы |\n\n```\n{}\n```\n",
        "a".repeat(180),
        "let long_line = 1; ".repeat(12)
    );
    let meeting = app.sidebar.meetings.get_mut(&id).unwrap();
    for (author, name) in [("2", "Маркетинг"), ("3", "Продажи"), (USER_ROOT_ID, "Вы")]
    {
        meeting.push(author, name, LineKind::Speech, long.clone(), Vec::new());
    }
    let title = "Медиаплан и смета рекламной кампании на первый квартал, последняя согласованная версия с правками продаж.xlsx";
    let link = |label: &str| ChatAction {
        id: label.to_owned(),
        label: label.to_owned(),
        kind: ChatActionKind::OpenPath {
            path: "x".to_owned(),
        },
    };
    let widgets = [
        (
            "статус",
            ChatWidget::Status {
                text: title.repeat(2),
            },
        ),
        (
            "файл",
            ChatWidget::File {
                title: title.to_owned(),
                path: format!("C:\\{title}"),
                open_label: "Открыть".to_owned(),
            },
        ),
        (
            "заметка",
            ChatWidget::Note {
                id: "1".to_owned(),
                title: title.to_owned(),
                text: title.repeat(3),
                quote: true,
            },
        ),
        (
            "картинка",
            ChatWidget::Image {
                title: title.to_owned(),
                path: "нет.png".to_owned(),
                alt: title.to_owned(),
            },
        ),
        (
            "кнопки",
            ChatWidget::Actions {
                actions: vec![link("Да"), link(title)],
            },
        ),
    ];
    meeting.push("4", "Юрист", LineKind::Waiting, String::new(), Vec::new());
    app.sidebar.pinned = true;
    let context = egui::Context::default();
    polygram_canvas::register_inter_fonts(&context);
    egui_extras::loaders::install_image_loaders(&context);
    let report = directory.join("call.json");
    std::fs::write(
        &report,
        serde_json::json!({ "state": "listening" }).to_string(),
    )
    .unwrap();
    let screens = widgets.iter().map(|(name, _)| *name).chain([
        "итог",
        "разговор",
        "обсуждение",
        "звонок",
        "участники",
    ]);
    let mut wide = Vec::new();
    for screen in screens {
        let extra = widgets
            .iter()
            .find(|(name, _)| *name == screen)
            .map(|(_, widget)| widget.clone());
        if let Some(meeting) = app.sidebar.meetings.get_mut(&id) {
            meeting.messages.retain(|line| line.time != "проба");
            for author in ["2", USER_ROOT_ID]
                .into_iter()
                .filter(|_| extra.is_some() || screen == "итог")
            {
                let kind = if screen == "итог" {
                    LineKind::Summary
                } else {
                    LineKind::Speech
                };
                meeting.push(
                    author,
                    "Маркетинг",
                    kind,
                    "Готово.".to_owned(),
                    extra.clone().into_iter().collect(),
                );
                let line = meeting.messages.last_mut().unwrap();
                line.time = "проба".to_owned();
            }
        }
        match screen {
            "обсуждение" => app.say_in_meeting(&id, "Что решим?", None),
            "звонок" => {
                app.open_meeting_call(&id, Call::new(&id, None, None, report.clone()))
            }
            "участники" => {
                app.end_meeting_call();
                app.sidebar.pick_meeting(Some(&id));
            }
            _ => {}
        }
        // Масштаб Windows на ноутбуке дробный: ширина не должна прирастать от округления.
        for (window, scale) in [
            (1920.0, 1.0),
            (1536.0, 1.25),
            (1366.0, 1.0),
            (1280.0, 1.5),
            (1097.3, 1.75),
            (1000.0, 1.0),
        ] {
            // Где начинается карта: всё, что рисуется правее панели, обрезано по этому краю.
            let mut edges = Vec::new();
            for frame in 0..30 {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(window, 768.0),
                    )),
                    time: Some(f64::from(frame) * 0.05),
                    ..Default::default()
                };
                input
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .native_pixels_per_point = Some(scale);
                let mut output = context.run_ui(input, |ui| app.draw_for_tests(ui));
                output.textures_delta.clear();
                let lefts = output
                    .shapes
                    .iter()
                    .map(|shape| shape.clip_rect)
                    .filter(|clip| (clip.right() - window).abs() < 1.0 && clip.left() > 100.0);
                edges.push(lefts.map(|clip| clip.left()).fold(f32::INFINITY, f32::min));
            }
            if edges[2..]
                .windows(2)
                .any(|pair| (pair[0] - pair[1]).abs() >= 0.5)
            {
                wide.push(format!("{screen}, окно {window} × {scale}"));
            }
        }
    }
    assert!(wide.is_empty(), "панель расширяется сама: {wide:?}");
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn application_rings_until_the_call_is_connected() {
    let mut call = Call::new("m", None, None, std::path::PathBuf::new());
    assert!(call.rings(), "первый гудок сразу после нажатия");
    assert!(!call.rings(), "следующий только после паузы");
    let mut connected = Call::new("m", None, None, std::path::PathBuf::new());
    connected.report.state = "listening".to_owned();
    assert!(!connected.rings(), "дальше гудит помощник");
}

fn claude_marketing(app: &mut PolygramApp) {
    let mut config = NodeAgentConfig {
        entity: NodeEntityKind::Agent,
        ..Default::default()
    };
    config.claude.enabled = true;
    app.sidebar.set_node_config("2", config);
}

/// Человек звонит одному узлу на Claude: приветствие сразу, ответ готовит Claude, а не быстрая модель.
#[test]
fn a_call_to_a_claude_node_is_a_talk_of_two() {
    let (mut app, directory) = company("meeting_direct");
    claude_marketing(&mut app);
    let id = "meeting-call-2".to_owned();
    app.sidebar.meetings.insert(
        id.clone(),
        Meeting {
            id: id.clone(),
            topic: "Звонок: Маркетинг".to_owned(),
            members: vec!["2".to_owned()],
            ..Default::default()
        },
    );
    app.meetings.question = "как удвоить продажи".to_owned();
    app.open_meeting_call(&id, Call::new(&id, None, None, directory.join("call.json")));
    assert_eq!(
        app.meetings.call.as_ref().unwrap().spoken(),
        [("2", "Маркетинг. Вопрос у меня, думаю над ответом.")]
    );
    assert!(app.sidebar.meetings[&id].messages[0]
        .text
        .contains("как удвоить продажи"));
    let (_, _, asked) = reply(&mut app, &id, "Начнём с цены. Она ниже рынка на треть.");
    assert!(
        asked.starts_with("ЗВОНОК.") && asked.contains("как удвоить продажи"),
        "{asked}"
    );
    let session = app.sidebar.meetings[&id].seats["2"].session.clone();
    assert!(
        !app.answers_fast_in_call("2", &session),
        "в звонке один на один отвечает Claude"
    );
    assert!(app
        .meetings
        .call
        .as_ref()
        .unwrap()
        .spoken()
        .iter()
        .any(|(_, text)| text.contains("Начнём с цены")));
    // Молчание объясняется несколько раз: Claude думает дольше.
    let phrases: Vec<_> = [5, 11, 26, 26]
        .into_iter()
        .filter_map(|seconds| app.meetings.call.as_mut().unwrap().say_after(seconds))
        .collect();
    assert_eq!(phrases.len(), 4);
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn poly_connects_only_with_someone_who_can_answer() {
    let (mut app, directory) = company("meeting_transfer");
    let ask = |app: &mut PolygramApp, node: &str| {
        crate::app::mcp::commands::execute(
            app,
            "call_node",
            serde_json::json!({ "agent_node": AGENT_ROOT_ID, "object_id": node, "question": "Как расти?" }),
        )
    };
    assert!(
        ask(&mut app, "3").unwrap_err().contains("согласию"),
        "никто не просил"
    );
    app.sidebar.start_poly_session();
    let session = app.poly_session();
    app.sidebar.ask_in_session(
        AGENT_ROOT_ID,
        &session,
        USER_ROOT_ID,
        "Да, набери".to_owned(),
        "yes".to_owned(),
    );
    app.sidebar
        .chats
        .get_mut(AGENT_ROOT_ID)
        .unwrap()
        .last_mut()
        .unwrap()
        .source_id = None;
    assert!(ask(&mut app, "4").unwrap_err().contains("отвечает человек"));
    assert!(ask(&mut app, "нет").is_err());
    claude_marketing(&mut app);
    assert_eq!(ask(&mut app, "2").unwrap()["connecting_to"], "Маркетинг");
    app.hurry_transfer();
    app.tick_transfer();
    assert_eq!(
        app.sidebar.selected_tree.as_deref(),
        Some("meeting-call-2"),
        "звонок открыт у собеседника"
    );
    app.end_meeting_call();
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

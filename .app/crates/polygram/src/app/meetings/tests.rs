use super::call::{beginning, Call, Report};
use super::talk::{lead, without_name, Lead, Person};
use super::*;
use crate::app::sidebar::state::NodeAgentConfig;
use crate::app::test_support::test_app;
use polygram_core::{Command, NodeKind};

/// Предприятие с Маркетингом (2), Продажами (3) и Юристом (4), последний — человек.
fn company(name: &str) -> (PolygramApp, std::path::PathBuf) {
    let (mut app, directory) = test_app(name);
    for (id, name, parent) in [("1", "Альфа", None), ("2", "Маркетинг", Some("1")), ("3", "Продажи", Some("1")), ("4", "Юрист", Some("1"))] {
        app.apply_cmd(Command::AddObject {
            id: Some(id.to_owned()),
            name: name.to_owned(),
            kind: if parent.is_none() { NodeKind::Department } else { NodeKind::Process },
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
    app.sidebar.set_node_config("4", NodeAgentConfig { entity: NodeEntityKind::Human, ..Default::default() });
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

fn reply_with<'a>(app: &mut PolygramApp, id: &str, text: impl Fn(Part) -> &'a str) -> (String, Part, String) {
    app.move_on(id);
    let turn = turn(app, id).expect("someone speaks");
    let text = text(turn.part);
    let seat = app.sidebar.meetings[id].seats[&turn.node].clone();
    let asked = app.sidebar.chats[&turn.node].iter().rfind(|line| line.event_id.as_deref() == Some(&turn.asked)).unwrap().text.clone();
    if let Some(session) = app.sidebar.sessions.get_mut(&turn.node).unwrap().iter_mut().find(|session| session.id == seat.session) {
        session.status = SessionStatus::Running;
    }
    app.sidebar.complete_session(&turn.node, &seat.session, text.to_owned(), unique_id("answer"), Vec::new(), SessionStatus::Done);
    assert!(app.move_on(id));
    (turn.node, turn.part, asked)
}

fn lines(app: &PolygramApp, id: &str) -> Vec<(String, LineKind, String)> {
    app.sidebar.meetings[id].messages.iter().map(|line| (line.name.clone(), line.kind, line.text.clone())).collect()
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
    assert!(asked.contains("Маркетинг: В рекламу."), "участники слышат друг друга");
    let (node, part, asked) = reply(&mut app, &id, "Спор о рекламе. Маркетинг, Ваше слово.\nСЛОВО: #2");
    assert_eq!((node.as_str(), part), (AGENT_ROOT_ID, Part::Lead));
    assert!(asked.contains("- «Маркетинг» #2"));
    let (node, _, asked) = reply(&mut app, &id, "Согласны на половину.");
    assert_eq!(node, "2");
    assert!(asked.contains("нужны менеджеры") && !asked.contains("В рекламу."), "повторно приходит только новое");
    reply(&mut app, &id, "ИТОГ\nДелим пополам.");

    let said = lines(&app, &id);
    assert_eq!(said[1], ("Маркетинг".to_owned(), LineKind::Speech, "В рекламу.".to_owned()));
    assert_eq!(said[3].2, "Спор о рекламе. Маркетинг, Ваше слово.");
    assert_eq!(said.last().unwrap(), &("Поли".to_owned(), LineKind::Summary, "Делим пополам.".to_owned()));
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
        let words = |part| if part == Part::Speak { "Мнение" } else { "Продолжаем.\nСЛОВО: #3" };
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
        assert_ne!(reply(&mut app, &id, text).0, "4", "за человека агент не отвечает");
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
    app.sidebar.set_node_config("4", NodeAgentConfig { entity: NodeEntityKind::Me, ..Default::default() });
    let id = meet(&mut app, &["2", "3", "4"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Можно подписывать?", None);
    assert!(app.sidebar.meetings[&id].waits_for("4"));
    reply(&mut app, &id, "Данных нет.");
    reply(&mut app, &id, "Возражаю.");
    let (_, _, asked) = reply(&mut app, &id, "Юрист, без Вас не решить.\nСЛОВО: #4");
    assert!(asked.contains("Ещё не ответили люди: «Юрист»") && asked.contains("- «Юрист» #4 (человек)"));
    assert!(app.sidebar.meetings[&id].round.is_none() && app.sidebar.meetings[&id].waits_for("4"));
    app.answer_for_person(&id, "4", "Можно");
    assert_eq!(reply(&mut app, &id, "ИТОГ\nПредлагаем подписать.").1, Part::Lead);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_forgotten_command_is_not_a_summary() {
    let (mut app, directory) = company("meeting_unclear");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Сколько заявок собрать?", None);
    reply(&mut app, &id, "Двадцать.");
    reply(&mut app, &id, "Пять уже есть.");
    assert_eq!(reply(&mut app, &id, "Есть спор, входят ли пять в план.").1, Part::Lead);
    assert!(app.sidebar.meetings[&id].proposal().is_none(), "утверждать ещё нечего");
    let (_, part, asked) = reply(&mut app, &id, "Предлагаем собрать двадцать.\nЗАДАЧА: #3 | собрать | 2027-01-15");
    assert!(part == Part::Sum && asked.contains("подведи итог"));
    let proposal = app.sidebar.meetings[&id].proposal().unwrap();
    assert_eq!((proposal.tasks.len(), app.sidebar.meetings[&id].round.is_none()), (1, true));
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn numbers_come_from_the_map_and_one_question_shows_its_addressee() {
    let (mut app, directory) = company("meeting_facts");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Сколько заявок?", None);
    let (_, _, asked) = reply(&mut app, &id, "Данных нет.");
    assert!(asked.contains("ДАННЫЕ КАРТЫ") && asked.contains("«Продажи» #3") && asked.contains("показателей нет, данных нет"));
    assert!(asked.contains("О чём: Распределить деньги."));
    app.say_in_meeting(&id, "О чём мы говорили?", Some("2"));
    assert_eq!(app.sidebar.meetings[&id].messages.last().unwrap().to, "2");
    let (node, _, asked) = reply(&mut app, &id, "О заявках.");
    assert_eq!(node, "2");
    assert!(asked.contains("Сколько заявок?") && asked.contains("Маркетинг: Данных нет."), "весь разговор: {asked}");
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
    assert_eq!((talk::visible("ИТОГ\nПредлагаем"), talk::visible("ИТО")), ("Предлагаем".to_owned(), String::new()));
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
    assert!(!app.sidebar.session("2", &seat.session).unwrap().status.is_open());
    app.move_on(&id);
    // Ключа нет: участник не ответил, слово переходит дальше.
    if app.sidebar.session("2", &seat.session).unwrap().status.is_open() {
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
    app.sidebar.append_message_once("2", MessageRole::User, "Личное".to_owned(), "own".to_owned());
    let own = app.sidebar.session_of_event("2", "own").unwrap();
    app.sidebar.complete_session("2", &own, "Ответ".to_owned(), "own-answer".to_owned(), Vec::new(), SessionStatus::Done);
    let id = meet(&mut app, &["2"], "");
    app.say_in_meeting(&id, "Вопрос", None);
    reply(&mut app, &id, "Ответ Совещанию");
    assert_eq!(app.sidebar.shown_session("2").unwrap().id, own);
    assert!(!app.sidebar.session("2", &own).unwrap().archived);
    app.sidebar.append_message_once("2", MessageRole::User, "Ещё".to_owned(), "own-2".to_owned());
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
    app.sidebar.meeting_draft.as_mut().unwrap().members.retain(|node| node != "2");
    app.save_draft();
    assert!(turn(&app, &id).is_none(), "говорящего убрали");
    app.move_on(&id);
    assert_eq!(turn(&app, &id).unwrap().node, "3");
    let crowd = Draft { members: vec!["2".to_owned(); MAX_REPLIES + 1], ..Draft::default() };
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
    assert_eq!(restored.meetings, app.sidebar.meetings, "после перезапуска обсуждение продолжается");
    let doc = crate::app::shared_map::capture_on(&app, "ДОМ");
    let shared = &doc[&format!("meeting/{id}")];
    assert_eq!(shared["device"], "ДОМ");
    assert!(shared.get("round").is_none());
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn the_chair_is_understood_or_the_talk_ends() {
    let person = |id: &str, name: &str| Person { id: id.to_owned(), name: name.to_owned(), human: false };
    let people = [person("2", "Маркетинг"), person("3", "Продажи")];
    let choice: Vec<&Person> = people.iter().collect();
    let word = |text: &str, id: &str| Lead::Word(text.to_owned(), id.to_owned());
    assert_eq!(lead("Спор о цене.\n**СЛОВО: #3**", &choice), word("Спор о цене.", "3"));
    assert_eq!(lead("Спор. СЛОВО: Маркетинг", &choice), word("Спор.", "2"));
    assert_eq!(lead("**ИТОГ**\nРешили.\n- Раз", &choice), Lead::Summary("Решили.\n- Раз".to_owned()));
    assert_eq!(lead("Итог: решили.", &choice), Lead::Summary("решили.".to_owned()));
    assert_eq!(lead("Все согласны.\nСЛОВО: #99", &choice), Lead::Unclear("Все согласны.".to_owned()));
    assert_eq!(without_name("**Продажи:** Да", "Продажи"), "Да");
    assert_eq!(without_name("Продажи растут", "Продажи"), "Продажи растут");
}

#[test]
fn a_voice_belongs_to_the_node_forever() {
    let (mut app, directory) = company("meeting_voice");
    let (first, second) = (app.voice_of("2"), app.voice_of("3"));
    assert_ne!(first, second);
    assert!(app.voice_title("2").starts_with("мужской") && app.voice_title("3").starts_with("женский"));
    assert_eq!((app.voice_of("2"), app.voice_of("3")), (first, second));
    assert_eq!(app.voice_title(AGENT_ROOT_ID), "женский, тёплый");
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn everyone_introduces_themselves_in_a_call_and_answers_by_name() {
    let (mut app, directory) = company("meeting_call");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.open_meeting_call(&id, Call::new(&id, None, None, directory.join("meeting.json")));
    assert!(lines(&app, &id)[0].2.starts_with("Поли, веду Совещание"));
    let (node, _, asked) = reply(&mut app, &id, "Маркетинг, у нас вопрос по CPA.");
    assert_eq!(node, "2");
    assert!(asked.contains("начни с представления") && asked.contains("звонок"));
    assert!(!app.move_on(&id), "две реплики уже ждут озвучивания");
    let done = app.sidebar.meetings[&id].messages[0].id.clone();
    let report = serde_json::json!({ "state": "listening", "done": [done], "heard": ["Продажи, сколько сделок?"] });
    std::fs::write(directory.join("meeting.json"), report.to_string()).unwrap();
    app.tick_meeting_call();
    assert_eq!(lines(&app, &id).last().unwrap().2, "Продажи, сколько сделок?");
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
    assert_eq!(call.spoken(), [(AGENT_ROOT_ID, "Слышу Вас, сейчас ответим.")]);
    assert_eq!(lines(&app, &id).last().unwrap().2, "Что с бюджетом?", "ожидание в разговор не записано");
    let call = app.meetings.call.as_mut().unwrap();
    assert_eq!(call.silent_for(60), Some("Готовим ответ, ещё несколько секунд."));
    assert_eq!(call.silent_for(5), None, "вторая фраза ждёт дольше");
    assert_eq!(call.silent_for(60), Some("Ещё немного, ответ уже готовится."));
    assert_eq!(call.silent_for(600), None, "третьей не бывает");

    let start = "По Складу на карте двенадцать из двадцати.";
    assert_eq!(beginning(&format!("{start} Не хвата")), Some(start));
    assert_eq!(beginning(start), None, "фраза может продолжиться");
    assert_eq!(beginning("Да. Не хвата"), None);
    app.meetings.call.as_mut().unwrap().begin("word-1", start);
    assert_eq!(app.unspoken("word-1", &format!("{start} Не хватает восьми.")).trim(), "Не хватает восьми.");
    assert_eq!(app.unspoken("word-1", "Другой ответ."), "Другой ответ.");
    assert_eq!(app.unspoken("word-2", start), start);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_report_of_an_older_helper_is_readable() {
    let report: Report = serde_json::from_str(r#"{"state":"error","notice":"Микрофон недоступен"}"#).unwrap();
    assert_eq!((report.state.as_str(), report.notice.as_str()), ("error", "Микрофон недоступен"));
}

#[test]
fn an_approved_summary_gives_tasks_to_their_owners() {
    let (mut app, directory) = company("meeting_approve");
    let id = meet(&mut app, &["2", "3"], AGENT_ROOT_ID);
    app.say_in_meeting(&id, "Что делаем?", None);
    let words = "ИТОГ\nПредлагаем рекламу. Утверждаете?\nЗАДАЧА: #2 | Запустить рекламу | 2027-01-15\nЗАДАЧА: #99 | Дать бюджет | ";
    let summary = |part| if part == Part::Lead { words } else { "Мнение." };
    reply_with(&mut app, &id, summary);
    reply_with(&mut app, &id, summary);
    let (_, _, asked) = reply_with(&mut app, &id, summary);
    assert!(asked.contains("#2 «Маркетинг»") && asked.contains("ЗАДАЧА:"), "{asked}");
    let line = app.sidebar.meetings[&id].proposal().unwrap().clone();
    assert_eq!(line.text, "Предлагаем рекламу. Утверждаете?");
    assert!(app.sidebar.todos.is_empty(), "до утверждения это только предложение");
    app.approve_summary(&id, &line.id, "Анна").unwrap();
    app.approve_summary(&id, &line.id, "Анна").unwrap();
    let task = &app.sidebar.todos["2"];
    assert_eq!((task.len(), task[0].title.as_str(), task[0].due.unwrap().to_string().as_str()), (1, "Запустить рекламу", "2027-01-15 00:00:00"));
    assert_eq!(app.sidebar.todos[USER_ROOT_ID][0].title, "Дать бюджет");
    assert!(app.sidebar.meetings[&id].proposal().is_none());

    // На автопилоте Поли итог не ждёт человека.
    app.set_autopilot(AGENT_ROOT_ID, true);
    app.say_in_meeting(&id, "А ещё?", None);
    let words = "ИТОГ\nНужен склад.\nЗАДАЧА: #3 | Найти склад | ";
    for _ in 0..3 {
        reply_with(&mut app, &id, |part| if part == Part::Lead { words } else { "Мнение." });
    }
    assert_eq!(app.sidebar.todos["3"][0].title, "Найти склад");
    assert_eq!(app.sidebar.meetings[&id].messages.last().unwrap().approved, "Поли на автопилоте");
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

use egui::{Event, PointerButton, Pos2};
use polygram_core::NodeKind;

use super::{Ask, Place, Setting, Stage, STOPPED};
use crate::app::sidebar::model::{SidebarTarget, AGENT_ROOT_ID};
use crate::app::sidebar::state::ChatWidget;
use crate::app::test_support::{test_app, viewport_input};
use crate::app::PolygramApp;

/// Окно Polygram целиком: время идёт вперёд, как у человека.
struct Screen {
    app: PolygramApp,
    context: egui::Context,
    time: f64,
    directory: std::path::PathBuf,
    texts: Vec<(String, Pos2)>,
}

impl Screen {
    fn new(name: &str) -> Self {
        let (mut app, directory) = test_app(name);
        app.voice.forget_key();
        app.claude.executor_for_tests(false);
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        app.sidebar.pinned = true;
        app.select_node(AGENT_ROOT_ID);
        let mut screen = Self {
            app,
            context,
            time: 0.0,
            directory,
            texts: Vec::new(),
        };
        screen.wait(3);
        screen
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let mut input = viewport_input(false, false, [0.0, 0.0], [1600.0, 900.0]);
        input.time = Some(self.time);
        input.events = events;
        let app = &mut self.app;
        let mut output = self.context.run_ui(input, |ui| app.draw_for_tests(ui));
        output.textures_delta.clear();
        self.texts.clear();
        for clipped in &output.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                self.texts.push((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.size() * 0.5,
                ));
            }
        }
    }

    fn wait(&mut self, frames: usize) {
        for _ in 0..frames {
            self.frame(Vec::new());
        }
    }

    fn press_at(&mut self, pos: Pos2, button: PointerButton) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        self.wait(8);
    }

    fn click(&mut self, name: &str) {
        let at = super::marks::visible(&self.context, name)
            .unwrap_or_else(|| panic!("{name} не видно: {:?}", self.texts))
            .center();
        self.press_at(at, PointerButton::Primary);
    }

    fn click_text(&mut self, text: &str) {
        let at = self
            .texts
            .iter()
            .rfind(|(shown, _)| shown == text)
            .unwrap_or_else(|| panic!("{text}: {:?}", self.texts))
            .1;
        self.press_at(at, PointerButton::Primary);
    }

    fn shows(&self, text: &str) -> bool {
        self.texts
            .iter()
            .any(|(shown, _)| shown.replace('\n', " ").contains(text))
    }

    fn write(&mut self, text: &str) {
        self.app.sidebar.composer = text.to_owned();
        self.app.submit_sidebar_text(&SidebarTarget::poly());
        self.wait(8);
    }

    fn last(&self) -> &str {
        &self.app.sidebar.chats[AGENT_ROOT_ID]
            .last()
            .expect("message")
            .text
    }

    fn add(&mut self, id: &str, name: &str, kind: NodeKind, parent: Option<&str>) {
        let command = polygram_core::Command::AddObject {
            id: Some(id.to_owned()),
            name: name.to_owned(),
            kind,
            at: Some([4, 4]),
            parent: parent.map(str::to_owned),
            direction: None,
            author: None,
            icon: None,
            description: None,
        };
        self.app.apply_cmd(command);
        self.app.sync_canvas_from_engine();
        self.wait(3);
    }

    fn end(self) {
        drop(self.app);
        std::fs::remove_dir_all(self.directory).expect("remove guide directory");
    }
}

#[test]
fn path_to_backups_is_shown_button_by_button() {
    let mut screen = Screen::new("guide_backups");
    screen.write("Где резервные копии?");
    assert_eq!(
        screen.last(),
        "Резервные копии лежат в настройках, окно сейчас закрыто."
    );
    screen.click_text("Показать путь");
    assert!(
        screen.shows("Шаг 1 из 3") && screen.shows("Нажмите шестерёнку. Откроются настройки."),
        "{:?}",
        screen.texts
    );
    screen.click(&format!("gear:{AGENT_ROOT_ID}"));
    assert!(
        screen.shows("Шаг 2 из 3") && screen.shows("Нажмите «Резервные копии»."),
        "{:?}",
        screen.texts
    );
    screen.click("section:Резервные копии");
    assert!(
        screen.shows("Шаг 3 из 3") && screen.shows("Здесь все копии карты."),
        "{:?}",
        screen.texts
    );
    screen.click_text("Понятно");
    assert!(!screen.app.guide.showing() && !screen.shows("Здесь все копии карты."));
    screen.end();
}

#[test]
fn wrong_click_stops_the_show_and_it_continues_from_the_right_place() {
    let mut screen = Screen::new("guide_wrong");
    screen.app.begin_show(Place::Backups).expect("show");
    screen.wait(8);
    screen.press_at(egui::pos2(1500.0, 850.0), PointerButton::Primary);
    assert!(
        screen.shows("Показ остановлен. Продолжить с нужного места?"),
        "{:?}",
        screen.texts
    );
    screen.click_text("Продолжить");
    assert!(
        screen.shows("Нажмите шестерёнку. Откроются настройки."),
        "{:?}",
        screen.texts
    );
    // Открыли не тот раздел: показ ведёт дальше оттуда, где человек оказался.
    screen.click(&format!("gear:{AGENT_ROOT_ID}"));
    assert!(screen.shows("Нажмите «Резервные копии»."));
    let escape = Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    screen.frame(vec![escape]);
    assert!(
        !screen.app.guide.showing() && screen.app.settings_window.is_open(),
        "Esc остановил показ, окно осталось"
    );
    assert_eq!(screen.last(), STOPPED);
    screen.end();
}

#[test]
fn first_process_is_created_with_the_right_button() {
    let mut screen = Screen::new("guide_process");
    screen.add("701", "Продажи", NodeKind::Department, None);
    let known: Vec<String> = screen
        .app
        .canvas
        .objects
        .iter()
        .map(|object| object.id.clone())
        .collect();
    screen.write("Как создать процесс?");
    screen.wait(20);
    assert!(
        screen.shows("Нажмите правой кнопкой мыши на свободном месте отдела."),
        "{:?}",
        screen.texts
    );
    screen.click(super::steps::CANVAS);
    assert!(
        screen.shows("Сейчас была левая кнопка мыши. Нажмите на отделе правой."),
        "{:?}",
        screen.texts
    );
    let at = super::marks::visible(&screen.context, super::steps::CANVAS)
        .expect("department")
        .center();
    screen.press_at(at, PointerButton::Secondary);
    assert!(
        screen.shows("Выберите «Создать Процесс в отделе»."),
        "{:?}",
        screen.texts
    );
    screen.click("menu:Создать Процесс в отделе");
    let new = screen
        .app
        .canvas
        .objects
        .iter()
        .find(|object| !known.contains(&object.id))
        .expect("process")
        .name
        .clone();
    assert!(
        screen
            .last()
            .starts_with(&format!("Готово: «{new}» стоит в отделе «")),
        "{}",
        screen.last()
    );
    assert!(!screen.app.guide.showing());
    screen.end();
}

#[test]
fn newcomer_connects_poly_and_then_workers() {
    let mut screen = Screen::new("guide_start");
    assert!(screen.shows("Здравствуйте! Я Поли."), "{:?}", screen.texts);
    screen.click_text("С чего начать?");
    assert!(screen.shows("Шаг 1 из 4"), "{:?}", screen.texts);
    screen.click(&format!("gear:{AGENT_ROOT_ID}"));
    if screen.shows("Нажмите «Аккаунты».") {
        screen.click("section:Аккаунты");
    }
    assert!(
        screen.shows("Шаг 3 из 4") && screen.shows("Так Я смогу отвечать на любые вопросы."),
        "{:?}",
        screen.texts
    );
    screen.click("connect:poly");
    assert!(
        !screen.shows("Показ остановлен") && !screen.shows("Шаг"),
        "на странице ключа показ молчит: {:?}",
        screen.texts
    );
    screen.app.voice.key_for_tests();
    screen.app.accounts.show();
    screen.wait(8);
    assert!(
        !screen.shows("Нажмите «Аккаунты»."),
        "раздел уже открыт, вход ещё проверяется"
    );
    screen.app.claude.signed_out_for_tests();
    screen.wait(8);
    assert!(
        screen.shows("Шаг 4 из 4") && screen.shows("Теперь исполнители."),
        "{:?}",
        screen.texts
    );
    screen.app.claude.executor_for_tests(true);
    screen.wait(3);
    assert_eq!(
        screen.last(),
        "Готово: Поли и исполнители подключены. Дальше создадим первый процесс?"
    );
    assert!(!screen.app.settings_window.is_open());
    screen.end();
}

#[test]
fn background_changes_at_once_and_returns() {
    let mut screen = Screen::new("guide_background");
    screen.write("Сделайте фон карты светлее");
    assert_eq!(
        (screen.last(), screen.app.canvas.background()),
        ("Сделала фон светлее.", Some([0x1a; 3]))
    );
    screen.click_text("Вернуть");
    assert_eq!(
        (screen.last(), screen.app.canvas.background()),
        ("Вернула как было.", None)
    );
    screen.write("Сделайте фон карты светлее");
    screen.app.canvas.set_background(Some([40, 40, 40]));
    screen.wait(3);
    assert!(
        screen.shows("Потом значение изменили в настройках.") && !screen.shows("Вернуть"),
        "{:?}",
        screen.texts
    );
    screen.write("Верните как было");
    assert_eq!(
        screen.app.canvas.background(),
        Some([40, 40, 40]),
        "чужое изменение не отменяется"
    );
    screen.end();
}

/// Просьба своими словами: оттенок считается от нынешнего фона, а не угадывается моделью.
#[test]
fn poly_makes_the_background_lighter_step_by_step() {
    let mut screen = Screen::new("guide_shade");
    for (wish, seen) in [
        ("lighter", Some([26; 3])),
        ("lighter", Some([46; 3])),
        ("darker", Some([26; 3])),
    ] {
        screen
            .app
            .change_by_poly("map_background", "", wish)
            .unwrap();
        assert_eq!(screen.app.canvas.background(), seen);
    }
    screen.end();
}

#[test]
fn costly_setting_waits_for_the_person() {
    let mut screen = Screen::new("guide_model");
    screen.add("701", "Продажи", NodeKind::Department, None);
    let change = |screen: &mut Screen, value: &str| {
        screen
            .app
            .change_by_poly("model", "701", value)
            .expect("change")
    };
    let reply = change(&mut screen, "gemini:умная");
    assert_eq!(
        (
            reply["changed"].as_bool(),
            reply["waits_for_person"].as_bool()
        ),
        (Some(false), Some(true))
    );
    assert_eq!(
        screen.app.sidebar.node_config("701").model,
        "",
        "без «Да» ничего не меняется"
    );
    screen.write("да");
    assert_eq!(screen.app.sidebar.node_config("701").model, "gemini:умная");
    change(&mut screen, "gemini:другая");
    screen.wait(3);
    screen.click_text("Не надо");
    assert_eq!(screen.app.sidebar.node_config("701").model, "gemini:умная");
    let id = screen
        .app
        .last_change(Stage::Declined)
        .expect("declined")
        .id;
    assert!(
        screen.app.answer_change(&id, true).is_err(),
        "решённый вопрос не решают второй раз"
    );
    // Чего Поли менять не может, она только показывает.
    for code in ["autopilot", "access", "key", "delete"] {
        assert!(Setting::from_code(code).is_err(), "{code}");
    }
    assert!(screen
        .app
        .change_by_poly("executor", "нет такого", "me")
        .is_err());
    screen.app.show_by_poly("autopilot", "701").expect("show");
    assert!(!screen.app.sidebar.node_config("701").claude.autopilot);
    screen.end();
}

#[test]
fn key_in_chat_is_hidden_and_never_kept() {
    let mut screen = Screen::new("guide_key");
    screen.app.voice.key_for_tests();
    let key = "AIzaSyD-1234567890abcdefghijklmnopq";
    screen.write(&format!("вот мой ключ {key}"));
    assert!(
        screen.shows("Ключ скрыт") && screen.last().starts_with("Ключ в чат не отправляйте"),
        "{:?}",
        screen.texts
    );
    assert!(
        !screen.app.voice.text_request_active(),
        "модель ключа не получает"
    );
    crate::app::persistence::save_now(&mut screen.app);
    let saved = std::fs::read_to_string(screen.directory.join("workspace.json")).expect("saved");
    assert!(!saved.contains(key));
    screen.click_text("Показать поле");
    assert!(screen.shows("Ключ вставляют здесь."), "{:?}", screen.texts);
    screen.end();
}

#[test]
fn replies_belong_to_the_last_words_only() {
    let mut screen = Screen::new("guide_replies");
    screen.write("Включите светлую тему");
    assert!(screen.shows("Сделать светлее"), "{:?}", screen.texts);
    screen.click_text("Не надо");
    assert!(!screen.shows("Сделать светлее") && screen.last() == "Хорошо, ничего не меняю.");
    screen.write("Удалите отдел");
    assert!(screen.last().starts_with("Удаляете только Вы."));
    screen.write("Верните как было");
    assert_eq!(screen.last(), "Возвращать нечего: настройки не менялись.");
    // Карточка переживает перезапуск.
    screen
        .app
        .guide_action(Ask::Change {
            setting: Setting::OldLines,
            node: String::new(),
            value: "on".to_owned(),
        })
        .expect("lines");
    let saved = serde_json::to_string(&screen.app.sidebar.chats).expect("save");
    let read: std::collections::BTreeMap<String, Vec<crate::app::sidebar::state::SidebarMessage>> =
        serde_json::from_str(&saved).expect("read");
    assert!(matches!(
        read[AGENT_ROOT_ID].last().expect("card").widgets[0],
        ChatWidget::Change(_)
    ));
    screen.end();
}

use super::*;

fn add_test_objects(app: &mut PolygramApp) {
    for command in [
        polygram_core::Command::AddObject {
            id: Some("1".to_owned()),
            name: "Предприятие «Альфа»".to_owned(),
            kind: NodeKind::Department,
            author: None,
            at: Some([0, 0]),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        },
        polygram_core::Command::AddObject {
            id: Some("205".to_owned()),
            name: "Рубка леса".to_owned(),
            kind: NodeKind::Process,
            author: None,
            at: Some([20, 0]),
            parent: Some("1".to_owned()),
            direction: None,
            icon: None,
            description: None,
        },
    ] {
        app.apply_cmd(command);
    }
    // Проверки чатов ниже говорят с агентом, а новые узлы исполняет «Я».
    app.sidebar.node_configs.clear();
}

fn run_frame(
    app: &mut PolygramApp,
    context: &egui::Context,
    input: egui::RawInput,
) -> egui::FullOutput {
    app.sidebar.pinned = true;
    context.run_ui(input, |ctx| {
        polygram_canvas::register_inter_fonts(ctx);
        egui_extras::loaders::install_image_loaders(ctx);
        let published = app.published();
        egui::CentralPanel::default().show(ctx, |ui| render(app, ui, &published));
        settings::render(app, ctx, &published);
        crate::app::settings_window::render(app, ctx);
    })
}

fn input() -> egui::RawInput {
    let mut input = egui::RawInput::default();
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(1280.0, 800.0),
    ));
    input
}

fn rendered_text(output: &egui::FullOutput) -> String {
    output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn poly_is_default_chat_and_legacy_window_is_absent() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_poly_default");
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    context.enable_accesskit();
    let mut output = run_frame(&mut app, &context, input());
    let text = rendered_text(&output);
    assert!(text.contains("Поли"), "{text}");
    for button in ["Прикрепить", "Звонок", "Диктовать", "Отправить"]
    {
        assert!(
            crate::app::test_support::labelled(&output, button).is_some(),
            "нет кнопки {button}"
        );
    }
    assert!(!text.contains("Выключена"));
    assert!(!text.contains("Агент #"));
    assert!(context
        .memory(|memory| memory.area_rect(egui::Id::unique("voice_control_window")))
        .is_none());
    output.textures_delta.clear();
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove Poly Sidebar test directory");
}

#[test]
fn user_row_opens_settings_where_the_name_is_changed() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_user_root");
    add_test_objects(&mut app);
    app.sidebar.select_user();
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    context.enable_accesskit();
    let mut output = run_frame(&mut app, &context, input());
    let text = rendered_text(&output);
    output.textures_delta.clear();
    assert!(text.contains("Заметок пока нет"), "{text}");
    for gone in ["Сегодня", "Задачи", "Ждут Вас"] {
        assert!(!text.lines().any(|line| line == gone), "{gone}: {text}");
    }
    assert!(
        crate::app::test_support::labelled(&output, "Отправить").is_none(),
        "{text}"
    );
    let position = |name: &str| text.lines().position(|line| line == name);
    assert!(position("Я") < position("Поли"), "{text}");
    assert_eq!(
        app.sidebar.selected_tree.as_deref(),
        Some(model::USER_ROOT_ID)
    );

    app.sidebar.open_settings(model::USER_ROOT_ID.to_owned());
    app.sidebar.user_name = "Андрей".to_owned();
    // Первый кадр нового окна только измеряет его размер.
    frame_text(&mut app, &context, input());
    let text = frame_text(&mut app, &context, input());
    assert!(text.contains("Настройки «Я»"), "{text}");
    assert!(text.lines().any(|line| line == "Андрей"), "{text}");
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove user Sidebar test directory");
}

#[test]
fn renders_selected_process_without_permanent_execution_sections() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_process_target");
    add_test_objects(&mut app);
    app.selected_objects = vec!["205".to_owned()];
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    context.enable_accesskit();
    let mut output = run_frame(&mut app, &context, input());
    let text = rendered_text(&output);
    for expected in ["Рубка леса", "ОПИСАНИЕ"] {
        assert!(text.contains(expected), "missing rendered text: {expected}");
    }
    assert!(!text.contains("Доказательство выполнения"));
    assert!(!text.contains("Агент #205"));
    output.textures_delta.clear();
    assert!(
        crate::app::test_support::labelled(&output, "Звонок").is_some(),
        "{text}"
    );
    assert_eq!(app.sidebar.selected_tree.as_deref(), Some("205"));
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove Process Sidebar test directory");
}

#[test]
fn one_live_line_appears_only_during_agent_activity() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_agent_activity");
    add_test_objects(&mut app);
    app.selected_objects = vec!["205".to_owned()];
    app.sidebar.composer = "Выполни шаг".to_owned();
    assert!(app.sidebar.send_message("205", "Рубка леса"));
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    let mut output = run_frame(&mut app, &context, input());
    let active_text = rendered_text(&output);
    assert!(active_text.contains("Агент работает…"), "{active_text}");
    for absent in [
        "Выполнение",
        "Доказательство",
        "Агент выполняет",
        "В процессе",
    ] {
        assert!(!active_text.contains(absent), "{absent}: {active_text}");
    }
    output.textures_delta.clear();

    std::thread::sleep(Duration::from_millis(260));
    let mut output = run_frame(&mut app, &context, input());
    let idle_text = rendered_text(&output);
    assert!(!idle_text.contains("Агент работает"), "{idle_text}");
    assert!(!app.sidebar.agent_is_active("205"));
    output.textures_delta.clear();
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove activity Sidebar test directory");
}

#[test]
fn department_and_poly_have_distinct_settings_titles() {
    let objects = [polygram_core::ObjectGeom {
        ix: 0,
        id: "1".to_owned(),
        name: "Альфа".to_owned(),
        kind: NodeKind::Department,
        rect: polygram_core::layout::Rect::new(0, 0, 1, 1),
        direction: None,
        requests: Vec::new(),
        results: Vec::new(),
        parent: None,
        icon: String::new(),
        description: String::new(),
    }];
    let department = model::SidebarTarget::resolve(&objects, Some("1"));
    assert_eq!(department.settings_title(), "Настройки Отдела");
    assert_eq!(
        model::SidebarTarget::poly().settings_title(),
        "Настройки Поли"
    );
}

#[test]
fn sidebar_reads_canonical_description_from_engine() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_engine_description");
    add_test_objects(&mut app);
    app.engine
        .apply(
            Scope::Root,
            Command::SetObjectDescription {
                object: "205".to_owned(),
                description: "Каноническое описание Процесса".to_owned(),
            },
        )
        .expect("set canonical description");
    app.selected_objects = vec!["205".to_owned()];
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    let mut output = run_frame(&mut app, &context, input());
    let text = rendered_text(&output);
    assert!(
        text.contains("Каноническое описание Процесса"),
        "text={text}"
    );
    output.textures_delta.clear();
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove canonical description test directory");
}

#[test]
fn deleted_target_returns_to_poly_chat() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_deleted_target");
    add_test_objects(&mut app);
    app.selected_objects = vec!["205".to_owned()];
    let published = app.published();
    sync_with_live_map(&mut app, &published);
    assert_eq!(app.sidebar.selected_tree.as_deref(), Some("205"));

    app.apply_cmd(polygram_core::Command::RemoveObject {
        object: "205".to_owned(),
    });
    let published = app.published();
    sync_with_live_map(&mut app, &published);
    assert_eq!(
        app.sidebar.selected_tree.as_deref(),
        Some(model::AGENT_ROOT_ID)
    );
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove deleted target test directory");
}

#[test]
fn department_chat_has_no_children_list() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_supervisor_children");
    add_test_objects(&mut app);
    app.selected_objects = vec!["1".to_owned()];
    // Дерево слева свёрнуто, чтобы имя процесса могло появиться только в чате.
    app.sidebar.query = "Альфа".to_owned();
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    let text = frame_text(&mut app, &context, input());
    for absent in [
        "ДЕТИ ОТДЕЛА",
        "Нет показателей",
        "Написать процессу",
        "ждёт",
    ] {
        assert!(!text.contains(absent), "{absent}: {text}");
    }
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove supervisor Sidebar test directory");
}

#[test]
fn new_node_belongs_to_the_user_and_waits_for_a_manual_reply() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_me_chat");
    add_process(&mut app, "205", "Рубка леса", None);
    assert_eq!(app.sidebar.node_entity("205"), state::NodeEntityKind::Me);
    app.selected_objects = vec!["205".to_owned()];
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    app.sidebar.composer = "Проверить пилу".to_owned();
    let target = model::SidebarTarget::resolve(&app.canvas.objects, Some("205"));
    app.submit_sidebar_text(&target);
    context.enable_accesskit();
    let mut output = run_frame(&mut app, &context, input());
    let text = rendered_text(&output);
    output.textures_delta.clear();
    assert!(
        crate::app::test_support::labelled(&output, "Ответить").is_some(),
        "{text}"
    );
    assert!(text.lines().any(|line| line == "Ожидает ответа"), "{text}");
    assert!(app.sidebar.awaiting_human_reply("205"));

    // Прежняя карта без записи об исполнителе остаётся за агентом.
    let mut snapshot = app.sidebar.snapshot();
    snapshot.node_configs.clear();
    app.sidebar.restore(snapshot);
    app.sync_canvas_from_engine();
    assert_eq!(app.sidebar.node_entity("205"), state::NodeEntityKind::Agent);
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove user node test directory");
}

#[test]
fn human_chat_waits_and_offers_manual_reply() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_human_chat");
    add_test_objects(&mut app);
    app.sidebar.set_node_config(
        "205",
        state::NodeAgentConfig {
            entity: state::NodeEntityKind::Human,
            model: String::new(),
            ..Default::default()
        },
    );
    app.sidebar.append_message_once(
        "205",
        state::MessageRole::User,
        "Нужен человек".to_owned(),
        "human-request".to_owned(),
    );
    app.selected_objects = vec!["205".to_owned()];
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    context.enable_accesskit();
    let mut output = run_frame(&mut app, &context, input());
    let text = rendered_text(&output);
    let reply = crate::app::test_support::labelled(
        &output,
        state::NodeEntityKind::Human.reply_label().unwrap(),
    )
    .is_some();
    for expected in ["Написать человеку...", "Ожидает ответа человека"]
    {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    output.textures_delta.clear();
    assert!(reply, "нет кнопки ответа человека");
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove human Sidebar test directory");
}

#[test]
fn process_settings_are_empty_and_escape_closes_modal() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_process_settings");
    add_test_objects(&mut app);
    app.selected_objects = vec!["205".to_owned()];
    app.sidebar.open_settings("205".to_owned());
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    let mut first_output = run_frame(&mut app, &context, input());
    first_output.textures_delta.clear();
    let mut output = run_frame(&mut app, &context, input());
    let text = rendered_text(&output);
    assert!(text.contains("Настройки Процесса"), "text={text}");
    assert!(!text.contains("Ключ Gemini"), "text={text}");
    for expected in [
        "Исполнитель и модель",
        "Агент",
        "Собственная модель",
        "Используется модель по умолчанию приложения",
    ] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    assert!(text.contains("Готово"), "text={text}");
    output.textures_delta.clear();

    let mut escape = input();
    escape.events = vec![egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    }];
    let mut output = run_frame(&mut app, &context, escape);
    output.textures_delta.clear();
    assert_eq!(app.sidebar.settings_target, None);
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove Process settings test directory");
}

#[test]
fn poly_settings_open_in_the_common_window() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_poly_settings");
    app.sidebar.open_settings(model::AGENT_ROOT_ID.to_owned());
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    let mut first_output = run_frame(&mut app, &context, input());
    first_output.textures_delta.clear();
    let mut settled_input = input();
    settled_input.time = Some(10.0);
    let mut output = run_frame(&mut app, &context, settled_input);
    let text = rendered_text(&output);
    assert!(
        text.contains("Настройки") && app.sidebar.settings_target.is_none(),
        "text={text}"
    );
    for expected in ["Модели", "Текст", "Изображения", "Видео"] {
        assert!(text.contains(expected), "missing {expected}: text={text}");
    }
    let has_fullscreen_backdrop = output.shapes.iter().any(|clipped| match &clipped.shape {
        egui::Shape::Rect(rect) => {
            rect.fill
                == egui::Color32::from_black_alpha(polygram_canvas::modal::MODAL_OVERLAY_ALPHA)
                && rect.rect.contains(egui::pos2(20.0, 780.0))
                && rect.rect.contains(egui::pos2(1260.0, 20.0))
        }
        _ => false,
    });
    let backdrop_rects: Vec<String> = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) if rect.rect.width() * rect.rect.height() > 100_000.0 => {
                Some(format!(
                    "{:?} fill={:?} clip={:?}",
                    rect.rect, rect.fill, clipped.clip_rect
                ))
            }
            _ => None,
        })
        .collect();
    assert!(
        has_fullscreen_backdrop,
        "missing fullscreen modal backdrop: {backdrop_rects:?}"
    );
    output.textures_delta.clear();

    // Подсказка о ключах может быть ниже видимой части: до неё доходят прокруткой.
    let mut text = String::new();
    for step in 1..=10 {
        let mut scroll = input();
        scroll.time = Some(10.0 + f64::from(step));
        scroll.events = vec![
            egui::Event::PointerMoved(egui::pos2(640.0, 400.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -400.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::default(),
            },
        ];
        text.push_str(&frame_text(&mut app, &context, scroll));
        if text.contains("Ключи меняются") {
            break;
        }
    }
    assert!(
        text.contains("Голос") && text.contains("Ключи меняются"),
        "text={text}"
    );
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove Poly settings test directory");
}

fn text_top(output: &egui::FullOutput, label: &str) -> Option<f32> {
    output
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos.y),
            _ => None,
        })
}

fn frame_text(app: &mut PolygramApp, context: &egui::Context, input: egui::RawInput) -> String {
    let mut output = run_frame(app, context, input);
    let text = rendered_text(&output);
    output.textures_delta.clear();
    text
}

#[test]
fn meetings_are_folded_until_opened_and_stay_open() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_meetings_fold");
    let meeting = crate::app::meetings::Meeting {
        id: "meeting-1".to_owned(),
        topic: "Старт года".to_owned(),
        ..Default::default()
    };
    app.sidebar.meetings.insert(meeting.id.clone(), meeting);
    let context = egui::Context::default();
    assert!(!frame_text(&mut app, &context, input()).contains("Старт года"));
    app.sidebar.query = "старт".to_owned();
    assert!(
        frame_text(&mut app, &context, input()).contains("Старт года"),
        "поиск раскрывает список"
    );
    app.sidebar.query.clear();
    app.sidebar
        .expanded
        .insert(super::tree::MEETINGS.to_owned());
    frame_text(&mut app, &context, input());
    assert!(frame_text(&mut app, &context, input()).contains("Старт года"));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_meeting_goes_to_the_archive_comes_back_and_is_deleted_only_after_a_question() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_meetings_archive");
    let id = "meeting-1".to_owned();
    let meeting = crate::app::meetings::Meeting {
        id: id.clone(),
        topic: "Старт года".to_owned(),
        ..Default::default()
    };
    app.sidebar.meetings.insert(id.clone(), meeting);
    app.sidebar
        .expanded
        .insert(super::tree::MEETINGS.to_owned());
    app.sidebar.unread.insert(id.clone());
    app.archive_meeting(&id, true);
    assert!(!app.sidebar.unread.contains(&id));
    let context = egui::Context::default();
    frame_text(&mut app, &context, input());
    let shown = frame_text(&mut app, &context, input());
    assert!(
        shown.contains("Архив: 1") && !shown.contains("Старт года"),
        "{shown}"
    );

    app.sidebar.selected_tree = Some(id.clone());
    app.sidebar.pinned = true;
    app.sidebar.confirm_meeting_delete = Some(id.clone());
    frame_text(&mut app, &context, input());
    assert!(frame_text(&mut app, &context, input()).contains("Точно удалить"));
    assert!(
        app.sidebar.meetings.contains_key(&id),
        "без ответа ничего не удаляется"
    );

    app.say_in_meeting(&id, "Продолжим", None);
    assert!(
        !app.sidebar.meetings[&id].archived,
        "слово возвращает разговор в список"
    );
    app.delete_meeting(&id);
    assert!(app.sidebar.meetings.is_empty() && app.sidebar.selected_tree.is_none());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn every_chat_shows_the_sessions_bar_and_the_description_field() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_every_chat");
    add_test_objects(&mut app);
    app.apply_cmd(Command::AddObject {
        id: Some("901".to_owned()),
        name: "Пустой отдел".to_owned(),
        kind: NodeKind::Department,
        author: None,
        at: None,
        parent: None,
        direction: None,
        icon: None,
        description: None,
    });
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    for (target, hint) in [
        (model::AGENT_ROOT_ID, "Добавьте краткое описание Поли."),
        ("901", "Инструкция агенту"),
        ("205", "Инструкция агенту"),
    ] {
        app.selected_objects = if target == model::AGENT_ROOT_ID {
            Vec::new()
        } else {
            vec![target.to_owned()]
        };
        app.sidebar.select_target(target.to_owned());
        for list_open in [false, true] {
            app.sidebar.session_list_open = list_open;
            let text = frame_text(&mut app, &context, input());
            assert!(text.contains("ОПИСАНИЕ"), "{target}: {text}");
            assert!(text.contains(hint), "{target}: {text}");
            assert!(text.contains("Сессий пока нет"), "{target}: {text}");
        }
    }
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove every chat directory");
}

#[test]
fn poly_description_is_saved_with_the_map_and_shown_in_her_chat() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_poly_description");
    assert!(app.sidebar.poly_description.is_empty());
    super::save_description(
        &mut app,
        model::AGENT_ROOT_ID.to_owned(),
        "Говори о кристаллах".to_owned(),
    );
    app.sidebar.select_poly();
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    let text = frame_text(&mut app, &context, input());
    assert!(text.contains("Говори о кристаллах"), "{text}");

    let json = serde_json::to_string(&app.sidebar.snapshot()).expect("snapshot JSON");
    let mut restored = super::SidebarState::default();
    restored.restore(serde_json::from_str(&json).expect("snapshot"));
    assert_eq!(restored.poly_description, "Говори о кристаллах");
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove poly description directory");
}

#[test]
fn new_session_button_is_shown_for_poly_and_agents() {
    use super::state::MessageRole;

    let (mut app, directory) = crate::app::test_support::test_app("sidebar_new_session");
    add_test_objects(&mut app);
    for target in ["agent-poly", "205"] {
        app.sidebar.append_message_once(
            target,
            MessageRole::User,
            "Запрос".to_owned(),
            format!("ask-{target}"),
        );
    }
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    app.sidebar.select_poly();
    let text = frame_text(&mut app, &context, input());
    assert!(text.contains("Новая сессия"), "{text}");
    app.selected_objects = vec!["205".to_owned()];
    app.sidebar.select_target("205".to_owned());
    let text = frame_text(&mut app, &context, input());
    assert!(
        text.contains("Сессия 1") && text.contains("Новая сессия"),
        "{text}"
    );
    make_human(&mut app, "205");
    let text = frame_text(&mut app, &context, input());
    assert!(!text.contains("Новая сессия"), "{text}");
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove new session directory");
}

#[test]
fn sessions_and_archive_live_inside_the_chat_and_not_in_the_tree() {
    use super::{sessions::SessionStatus, state::MessageRole};

    let (mut app, directory) = crate::app::test_support::test_app("sidebar_sessions");
    add_test_objects(&mut app);
    app.selected_objects = vec!["205".to_owned()];
    for (index, title) in ["Осмотр", "Расчёт"].into_iter().enumerate() {
        let event = format!("ask-{index}");
        app.sidebar.start_session("205");
        app.sidebar
            .append_message_once("205", MessageRole::User, title.to_owned(), event.clone());
        let id = app.sidebar.session_of_event("205", &event).unwrap();
        app.sidebar.complete_session(
            "205",
            &id,
            format!("Итог {title}"),
            format!("answer-{index}"),
            Vec::new(),
            SessionStatus::Done,
        );
    }
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    let text = frame_text(&mut app, &context, input());
    assert!(
        text.contains("Итог Расчёт") && text.contains("Сессия 2"),
        "{text}"
    );
    assert!(
        !text.contains("Осмотр"),
        "видна только открытая сессия: {text}"
    );

    app.sidebar.session_list_open = true;
    let text = frame_text(&mut app, &context, input());
    assert!(
        text.contains("Архив: 1") && !text.contains("Осмотр"),
        "{text}"
    );

    app.sidebar.session_query = "осмо".to_owned();
    let mut text = String::new();
    let mut offset = f32::MAX;
    // Раскрытие архива анимируется, поэтому нужны несколько кадров.
    for frame in 0..30 {
        let mut raw = input();
        raw.time = Some(1.0 + f64::from(frame) * 0.1);
        let mut output = run_frame(&mut app, &context, raw);
        text = rendered_text(&output);
        let top = |label: &str| text_top(&output, label);
        if let (Some(archive), Some(restore)) = (top("Архив: 1"), top("Вернуть")) {
            offset = restore - archive;
        }
        output.textures_delta.clear();
    }
    assert!(
        text.contains("Осмотр") && text.contains("Вернуть"),
        "{text}"
    );
    assert!(
        offset > 0.0 && offset < 60.0,
        "строка архива сразу под заголовком: {offset}"
    );

    let first = app.sidebar.chat_sessions("205")[0].id.clone();
    app.sidebar.view_session("205", &first);
    let text = frame_text(&mut app, &context, input());
    assert!(
        text.contains("Итог Осмотр") && !text.contains("Итог Расчёт"),
        "{text}"
    );
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove sessions Sidebar test directory");
}

#[test]
fn session_colors_follow_the_status_priority() {
    use super::{session_panel::status_color, sessions::SessionStatus};

    let theme = polygram_canvas::Theme::dark();
    let (red, grey) = (theme.status_deficit, theme.text_dim);
    for (status, paused, expected) in [
        (SessionStatus::Running, false, None),
        (SessionStatus::Running, true, Some(grey)),
        (SessionStatus::AwaitingHuman, false, Some(red)),
        (SessionStatus::AwaitingHuman, true, Some(grey)),
        (SessionStatus::Error, false, Some(red)),
        (SessionStatus::Error, true, Some(red)),
        (SessionStatus::Done, false, None),
        (SessionStatus::Done, true, None),
    ] {
        assert_eq!(
            status_color(status, paused),
            expected,
            "{status:?} {paused}"
        );
    }
}

/// Кадры с вводом: время идёт вперёд, чтобы всплывающие области успели появиться.
struct Screen {
    context: egui::Context,
    time: f64,
}

impl Screen {
    fn new() -> Self {
        let context = egui::Context::default();
        context.set_pixels_per_point(1.0);
        Self { context, time: 1.0 }
    }

    fn frame(&mut self, app: &mut PolygramApp, events: Vec<egui::Event>) -> egui::FullOutput {
        self.time += 0.5;
        let mut raw = input();
        raw.time = Some(self.time);
        raw.events = events;
        let mut output = run_frame(app, &self.context, raw);
        output.textures_delta.clear();
        output
    }

    fn text(&mut self, app: &mut PolygramApp, events: Vec<egui::Event>) -> String {
        rendered_text(&self.frame(app, events))
    }

    fn focus_input(&mut self, app: &mut PolygramApp, target: &str) {
        self.frame(app, Vec::new());
        self.context
            .memory_mut(|memory| memory.request_focus(composer::input_id(target)));
        self.frame(app, Vec::new());
    }

    fn type_text(&mut self, app: &mut PolygramApp, value: &str) -> String {
        self.frame(app, vec![egui::Event::Text(value.to_owned())]);
        self.text(app, Vec::new())
    }

    fn press(&mut self, app: &mut PolygramApp, key: egui::Key) -> String {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        };
        self.frame(app, vec![event(true), event(false)]);
        self.text(app, Vec::new())
    }

    fn click(&mut self, app: &mut PolygramApp, position: egui::Pos2) -> String {
        let button = |pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        self.frame(app, vec![egui::Event::PointerMoved(position)]);
        self.frame(app, vec![button(true)]);
        self.frame(app, vec![button(false)]);
        self.text(app, Vec::new())
    }
}

/// Последнее вхождение: списки и подсказки рисуются поверх дерева.
fn text_center(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    output
        .shapes
        .iter()
        .rev()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            _ => None,
        })
}

fn add_process(app: &mut PolygramApp, id: &str, name: &str, parent: Option<&str>) {
    app.apply_cmd(Command::AddObject {
        id: Some(id.to_owned()),
        name: name.to_owned(),
        kind: NodeKind::Process,
        author: None,
        at: None,
        parent: parent.map(str::to_owned),
        direction: None,
        icon: None,
        description: None,
    });
}

fn make_human(app: &mut PolygramApp, id: &str) {
    app.sidebar.set_node_config(
        id,
        state::NodeAgentConfig {
            entity: state::NodeEntityKind::Human,
            model: String::new(),
            ..Default::default()
        },
    );
}

#[test]
fn at_sign_lists_allowed_nodes_and_sends_from_the_department() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_mention_keys");
    add_test_objects(&mut app);
    add_process(&mut app, "206", "Склад", Some("1"));
    add_process(&mut app, "207", "Чужой процесс", None);
    make_human(&mut app, "206");
    app.selected_objects = vec!["1".to_owned()];
    // Поиск оставляет в дереве только отдел: имена процессов видны лишь в списке «@».
    app.sidebar.query = "Альфа".to_owned();
    let mut screen = Screen::new();
    screen.focus_input(&mut app, "1");

    let text = screen.type_text(&mut app, "@");
    assert!(
        text.contains("Рубка леса") && text.contains("Склад"),
        "{text}"
    );
    assert!(!text.contains("Чужой процесс"), "{text}");

    // Стрелка и Enter выбирают получателя, а не отправляют сообщение.
    screen.press(&mut app, egui::Key::ArrowDown);
    let text = screen.press(&mut app, egui::Key::Enter);
    assert_eq!(app.sidebar.outgoing_target.as_deref(), Some("206"));
    assert!(
        app.sidebar.composer.is_empty(),
        "{:?}",
        app.sidebar.composer
    );
    assert!(app.sidebar.chats.is_empty());
    assert!(
        text.contains("Кому: Склад") && text.contains("Отмена"),
        "{text}"
    );
    assert!(text.contains("Написать процессу «Склад»..."), "{text}");

    screen.type_text(&mut app, "Проверь остатки");
    // Enter отправляет и с курсором посреди слова, не разрывая его.
    screen.press(&mut app, egui::Key::ArrowLeft);
    screen.press(&mut app, egui::Key::Enter);
    let message = &app.sidebar.chats["206"][0];
    assert_eq!(message.text, "Проверь остатки");
    assert_eq!(message.source_id.as_deref(), Some("1"));
    assert_eq!(app.sidebar.outgoing_target, None);
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove mention directory");
}

#[test]
fn at_sign_filters_closes_and_accepts_a_click() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_mention_mouse");
    add_test_objects(&mut app);
    add_process(&mut app, "206", "Склад", Some("1"));
    app.selected_objects = vec!["1".to_owned()];
    app.sidebar.query = "Альфа".to_owned();
    let mut screen = Screen::new();
    screen.focus_input(&mut app, "1");

    let text = screen.type_text(&mut app, "Привет, @скл");
    assert!(
        text.contains("Склад") && !text.contains("Рубка леса"),
        "{text}"
    );
    let text = screen.press(&mut app, egui::Key::Escape);
    assert!(!text.contains("Склад"), "Esc закрывает список: {text}");
    assert_eq!(app.sidebar.composer, "Привет, @скл");

    app.sidebar.mention_closed = None;
    let output = screen.frame(&mut app, Vec::new());
    let output = text_center(&output, "Склад")
        .map(|_| output)
        .unwrap_or_else(|| screen.frame(&mut app, Vec::new()));
    let row = text_center(&output, "Склад").expect("строка списка");
    let text = screen.click(&mut app, row);
    assert_eq!(app.sidebar.outgoing_target.as_deref(), Some("206"));
    assert_eq!(app.sidebar.composer, "Привет, ");
    assert!(text.contains("Кому: Склад"), "{text}");

    let output = screen.frame(&mut app, Vec::new());
    let cancel = text_center(&output, "Отмена").expect("отмена");
    screen.click(&mut app, cancel);
    assert_eq!(app.sidebar.outgoing_target, None);
    assert_eq!(app.sidebar.composer, "Привет, ");
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove mention mouse directory");
}

#[test]
fn process_can_write_only_to_its_department_without_result_links() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_mention_process");
    add_test_objects(&mut app);
    add_process(&mut app, "206", "Склад", Some("1"));
    app.selected_objects = vec!["205".to_owned()];
    app.sidebar.query = "Рубка".to_owned();
    let mut screen = Screen::new();
    screen.focus_input(&mut app, "205");
    let text = screen.type_text(&mut app, "@");
    assert!(text.contains("Предприятие «Альфа»"), "{text}");
    assert!(
        !text.contains("Склад"),
        "сосед без связи недоступен: {text}"
    );
    // Имя, дописанное целиком, выбирает получателя без списка.
    screen.type_text(&mut app, "предприятие «альфа» готово");
    assert_eq!(app.sidebar.outgoing_target.as_deref(), Some("1"));
    assert_eq!(app.sidebar.composer, "готово");
    let text = screen.text(&mut app, Vec::new());
    assert!(text.contains("Кому: Предприятие «Альфа»"), "{text}");

    add_process(&mut app, "208", "Одиночка", None);
    app.selected_objects = vec!["208".to_owned()];
    screen.focus_input(&mut app, "208");
    let text = screen.type_text(&mut app, "@");
    assert!(text.contains("Нет разрешённых получателей"), "{text}");
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove mention process directory");
}

#[test]
fn message_actions_appear_on_hover_and_answer_the_sender() {
    let (mut app, directory) = crate::app::test_support::test_app("sidebar_hover_actions");
    add_test_objects(&mut app);
    make_human(&mut app, "1");
    app.route_node_message(
        "205",
        None,
        "1",
        "Готово 42".to_owned(),
        Vec::new(),
        0,
        None,
    )
    .expect("process reports to its department");
    app.selected_objects = vec!["1".to_owned()];
    let mut screen = Screen::new();
    screen.frame(&mut app, Vec::new());
    let output = screen.frame(&mut app, Vec::new());
    let text = rendered_text(&output);
    assert!(
        text.contains("Готово 42") && !text.contains("От узла"),
        "{text}"
    );
    assert!(
        !text.contains("Передать") && !text.contains("Написать процессу"),
        "{text}"
    );

    let bubble = text_center(&output, "Готово 42").expect("сообщение");
    screen.frame(&mut app, vec![egui::Event::PointerMoved(bubble)]);
    // Действия — иконки под сообщением, название видно при наведении.
    for step in 0..60 {
        let at = egui::pos2(bubble.x + 300.0 - step as f32 * 10.0, bubble.y + 24.0);
        screen.frame(&mut app, vec![egui::Event::PointerMoved(at)]);
        screen.click(&mut app, at);
        if app.sidebar.outgoing_target.is_some() {
            break;
        }
    }
    assert_eq!(app.sidebar.outgoing_target.as_deref(), Some("205"));
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove hover directory");
}

#[test]
fn session_line_shows_details_on_hover_and_opens_the_list_on_click() {
    use super::state::MessageRole;

    let (mut app, directory) = crate::app::test_support::test_app("sidebar_session_line");
    add_test_objects(&mut app);
    app.selected_objects = vec!["205".to_owned()];
    app.sidebar.append_message_once(
        "205",
        MessageRole::User,
        "Осмотреть лес".to_owned(),
        "ask".to_owned(),
    );
    let mut screen = Screen::new();
    screen.frame(&mut app, Vec::new());
    let output = screen.frame(&mut app, Vec::new());
    let line = text_center(&output, "Сессия 1").expect("строка сессии");
    assert!(!rendered_text(&output).contains("Вы · "));

    screen.frame(&mut app, vec![egui::Event::PointerMoved(line)]);
    screen.frame(&mut app, Vec::new());
    let text = screen.text(&mut app, Vec::new());
    assert!(text.contains("Вы · "), "{text}");
    assert!(!text.contains("В процессе"), "{text}");

    let text = screen.click(&mut app, line);
    assert!(app.sidebar.session_list_open);
    assert!(text.contains("Осмотреть лес"), "{text}");
    screen.click(&mut app, line);
    assert!(!app.sidebar.session_list_open);
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove session line directory");
}

/// Нажатие в чате доходит до приложения.
#[test]
fn dictation_buttons_of_a_chat_are_heard() {
    let mut app = PolygramApp::new();
    add_test_objects(&mut app);
    app.sidebar.pinned = true;
    let target = model::SidebarTarget::resolve(&app.published().geometry.objects, None);
    let voice = crate::app::voice::VoicePanelData {
        dictation_notice: "Речи не слышно.".to_owned(),
        ..Default::default()
    };
    let context = egui::Context::default();
    context.enable_accesskit();
    let mut time = 1.0;
    let mut frame = |events: Vec<egui::Event>| {
        time += 0.5;
        let mut raw = input();
        raw.time = Some(time);
        raw.events = events;
        let mut action = composer::ComposerAction::default();
        let mut output = context.run_ui(raw, |ctx| {
            polygram_canvas::register_inter_fonts(ctx);
            egui_extras::loaders::install_image_loaders(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                action = process::show(
                    ui,
                    &mut app.sidebar,
                    &target,
                    &voice,
                    &[],
                    &[],
                    false,
                    None,
                    None,
                    false,
                    false,
                    None,
                    &Default::default(),
                );
            });
        });
        output.textures_delta.clear();
        (output, action)
    };
    frame(Vec::new());
    let mut press = |label: &str| {
        let pos = {
            let output = frame(Vec::new()).0;
            crate::app::test_support::labelled(&output, label).unwrap()
        };
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos)]);
        frame(vec![button(true)]);
        frame(vec![button(false)]).1
    };
    assert!(press("Диктовать").dictate);
    assert!(press("Закрыть").close_dictation_notice);
}

use super::*;
use crate::app::test_support::{run_ui, test_app, viewport_input};
use sha2::{Digest, Sha256};

fn release(version: &str, content: &[u8]) -> Release {
    Release {
        version: version.to_owned(),
        url: "https://example.com/a.exe".to_owned(),
        size: content.len() as u64,
        sha256: Sha256::digest(content)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    }
}

fn state() -> UpdateState {
    UpdateState::in_directory(true, &std::env::temp_dir().join("polygram_updates_missing"))
}

#[test]
fn automatic_update_is_on_by_default_and_choice_survives_restart() {
    let root =
        std::env::temp_dir().join(format!("polygram_update_settings_{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut state = UpdateState::in_directory(true, &root);
    assert!(state.settings.automatic);
    state.set_automatic(false);
    assert!(!UpdateState::in_directory(true, &root).settings.automatic);
    std::fs::write(root.join(SETTINGS_FILE), "{битый").unwrap();
    assert!(UpdateState::in_directory(true, &root).settings.automatic);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn repository_run_never_checks_for_updates() {
    let (mut app, directory) = test_app("update_disabled");
    assert!(!app.updates.enabled);
    app.tick_updates(&egui::Context::default());
    assert!(app.updates.receiver.is_none());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn offline_check_is_silent_and_retried() {
    let mut state = state();
    let now = Instant::now();
    assert!(state
        .accept(Event::Checked(Err("нет сети".into())), now)
        .is_some());
    assert!(state.error.is_none() && state.notification().is_none());
    assert_eq!(state.next_check, now + Duration::from_secs(60));
    let repeated = state.accept(Event::Checked(Err("нет сети".into())), now);
    assert!(
        repeated.is_none(),
        "журнал не заполняется одинаковыми записями"
    );
}

#[test]
fn notification_waits_for_download_only_when_automatic() {
    let new = release("9.0.0", b"x");
    let mut state = state();
    state.stage = Stage::Downloading(new.clone());
    assert!(state.notification().is_none());
    state.accept(
        Event::Downloaded(Ok(PathBuf::from("a.exe"))),
        Instant::now(),
    );
    assert_eq!(state.notification(), Some(&new));
    state.dismissed = Some("9.0.0".into());
    assert!(state.notification().is_none());
    state.stage = Stage::Available(release("9.0.1", b"x"));
    assert!(
        state.notification().is_some(),
        "о следующей версии сообщаем снова"
    );
}

#[test]
fn failed_download_keeps_offer_and_explains_only_requested_one() {
    let mut state = state();
    state.stage = Stage::Downloading(release("9.0.0", b"x"));
    state.accept(Event::Downloaded(Err("обрыв".into())), Instant::now());
    assert!(matches!(state.stage, Stage::Available(_)) && state.error.is_none());
    state.stage = Stage::Downloading(release("9.0.0", b"x"));
    state.install_requested = true;
    state.accept(Event::Downloaded(Err("обрыв".into())), Instant::now());
    assert!(state.error.is_some() && !state.install_requested);
}

#[test]
fn update_saves_map_and_copy_before_installer_and_closes() {
    let (mut app, directory) = test_app("update_install");
    let installer = directory.join("setup.exe");
    std::fs::write(&installer, b"installer").unwrap();
    app.updates.stage = Stage::Ready(release("9.0.0", b"installer"), installer.clone());
    let output = run_ui(
        &egui::Context::default(),
        viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]),
        |ctx| {
            app.install_update_with(ctx, |path| {
                assert_eq!(path, installer);
                assert!(
                    directory.join("workspace.json").exists(),
                    "карта уже сохранена"
                );
                Ok(())
            })
        },
    );
    assert!(output.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .contains(&egui::ViewportCommand::Close));
    assert!(app
        .persistence
        .backups
        .list()
        .iter()
        .any(|copy| copy.kind == BackupKind::BeforeUpdate));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

/// Возвращает, запустился ли установщик без нажатия кнопки.
fn installs_without_button(app: &mut PolygramApp) -> bool {
    let mut started = false;
    run_ui(
        &egui::Context::default(),
        viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]),
        |ctx| {
            app.install_when_free(ctx, |_| {
                started = true;
                Ok(())
            })
        },
    );
    started
}

#[test]
fn downloaded_version_installs_itself_once_and_only_when_free() {
    let (mut app, directory) = test_app("update_automatic");
    app.updates = UpdateState::in_directory(true, &directory);
    let installer = directory.join("setup.exe");
    std::fs::write(&installer, b"installer").unwrap();
    app.updates.stage = Stage::Ready(release("9.0.0", b"installer"), installer.clone());
    assert!(
        !installs_without_button(&mut app),
        "человек только что работал"
    );

    let quiet = Instant::now().checked_sub(QUIET_INTERVAL).unwrap();
    app.updates.last_activity = quiet;
    app.sidebar.composer = "недописанное сообщение".into();
    assert!(!installs_without_button(&mut app), "черновик не теряется");
    app.sidebar.composer.clear();
    app.updates.settings.automatic = false;
    assert!(
        !installs_without_button(&mut app),
        "автообновление выключено"
    );
    app.updates.settings.automatic = true;
    app.open_settings(crate::app::settings_window::Section::Devices);
    assert!(
        !installs_without_button(&mut app),
        "человек читает настройки"
    );
    app.updates.last_activity = Instant::now().checked_sub(SETTINGS_INTERVAL).unwrap();

    assert!(
        installs_without_button(&mut app),
        "забытые настройки не держат обновление"
    );
    assert!(app
        .persistence
        .backups
        .list()
        .iter()
        .any(|copy| copy.kind == BackupKind::BeforeUpdate));
    // Установка не удалась, и открылась прежняя версия: по кругу она не ставится.
    app.close_settings();
    app.updates = UpdateState::in_directory(true, &directory);
    app.updates.last_activity = quiet;
    app.updates.stage = Stage::Ready(release("9.0.0", b"installer"), installer.clone());
    assert!(!installs_without_button(&mut app));
    app.updates.stage = Stage::Ready(release("9.0.1", b"installer"), installer);
    assert!(
        installs_without_button(&mut app),
        "следующая версия ставится сама"
    );
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn minimized_polygram_updates_itself_despite_the_last_click() {
    let (mut app, directory) = test_app("update_minimized");
    app.updates = UpdateState::in_directory(true, &directory);
    app.updates.next_check = Instant::now() + Duration::from_secs(3600);
    app.updates.last_activity = Instant::now().checked_sub(QUIET_INTERVAL).unwrap();
    // Подменённый файл не запускается: по отказу видно, что до установки дошло.
    let installer = directory.join("setup.exe");
    std::fs::write(&installer, b"tampered!").unwrap();
    app.updates.stage = Stage::Ready(release("9.0.0", b"installer"), installer);
    let mut input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
    input.events.push(egui::Event::PointerGone);
    run_ui(&egui::Context::default(), input, |ctx| {
        app.advance_updates(ctx, true)
    });
    assert!(app.updates.error.is_some());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn replaced_installer_is_not_run_and_polygram_stays_open() {
    let (mut app, directory) = test_app("update_tampered");
    let installer = directory.join("setup.exe");
    std::fs::write(&installer, b"tampered!").unwrap();
    app.updates.stage = Stage::Ready(release("9.0.0", b"installer"), installer.clone());
    let output = run_ui(
        &egui::Context::default(),
        viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]),
        |ctx| app.install_update_with(ctx, |_| panic!("подменённый файл запущен")),
    );
    assert!(!output.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .contains(&egui::ViewportCommand::Close));
    assert!(app.updates.error.is_some() && !installer.exists());
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

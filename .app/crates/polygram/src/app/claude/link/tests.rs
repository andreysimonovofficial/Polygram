use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use super::client::{Failure, Remote};
use super::host::tests::host;
use super::secure::Secret;
use crate::app::claude::run::Event;
use crate::app::claude::{ClaudeAccess, Request, Start};

/// Ноутбук и сервер говорят через ретранслятор, который всё видит.
fn connected(folder: &str) -> (Arc<Mutex<super::Host>>, Arc<Mutex<String>>, impl Fn(Secret) -> Remote) {
    let host = Arc::new(Mutex::new(host(folder, ClaudeAccess::Edit)));
    let seen = Arc::new(Mutex::new(String::new()));
    let (server, relay) = (host.clone(), seen.clone());
    let remote = move |secret: Secret| {
        let (server, relay, route) = (server.clone(), relay.clone(), secret.route());
        Remote::with_transport(
            secret,
            Arc::new(move |to: &str, body: &str| {
                assert_eq!(to, route);
                let reply = server.lock().unwrap().answer(body, Err("нет ключа".to_owned()));
                relay.lock().unwrap().push_str(&format!("{body}\n{reply}\n"));
                Ok(reply)
            }),
        )
    };
    (host, seen, remote)
}

#[test]
fn laptop_is_paired_by_code_and_the_relay_learns_nothing() {
    let (host, seen, remote) = connected("C:\\Секретная папка");
    let code = host.lock().unwrap().secret.clone().unwrap().code_text();
    let secret = remote(Secret::from_code(&code).unwrap()).pair().unwrap();
    assert_eq!(remote(secret.clone()).info().unwrap().folders, ["C:\\Секретная папка"]);

    // Второе устройство с тем же кодом не войдёт.
    assert!(remote(Secret::from_code(&code).unwrap()).pair().is_err());
    let seen = seen.lock().unwrap();
    assert!(!seen.contains("Секретная") && !seen.contains(&code) && !seen.contains("folders"));
    drop(seen);

    // Новый код сразу отключает прежний ноутбук.
    host.lock().unwrap().secret = Some(Secret::new().unwrap());
    assert!(matches!(remote(secret).info(), Err(Failure::Refused(_))));
}

#[test]
fn refusal_of_the_server_reaches_the_chat() {
    let folder = std::env::temp_dir().to_string_lossy().into_owned();
    let (host, _, remote) = connected(&folder);
    let code = host.lock().unwrap().secret.clone().unwrap();
    let remote = remote(remote(code).pair().unwrap());
    let request = |folder: &str| Request {
        request_id: "r".to_owned(),
        target_id: "205".to_owned(),
        chat_session: String::new(),
        prompt: "Сделай".to_owned(),
        system: String::new(),
        folder: folder.to_owned(),
        access: ClaudeAccess::Edit,
        map: false,
        server: true,
    };
    let answer = |request: Request| {
        let (sender, events) = std::sync::mpsc::channel();
        remote.work(&request, &Start::New, &AtomicBool::new(false), &sender);
        events.try_iter().last().unwrap()
    };
    for (folder, reason) in [("C:\\Windows", "не разрешена"), (folder.as_str(), "нет ключа")] {
        let Event::Finished { result: Err(error), .. } = answer(request(folder)) else { panic!("{reason}") };
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn window_shows_both_sides_and_never_the_code() {
    use crate::app::test_support::{run_ui, test_app, viewport_input};
    let (mut app, directory) = test_app("claude_server_window");
    app.claude.links.host = host("C:\\Проекты", ClaudeAccess::Edit);
    let code = app.claude.links.host.secret.clone().unwrap().code_text();
    app.open_settings(crate::app::settings_window::Section::Devices);
    app.claude.links.code_input.clone_from(&code);
    let context = egui::Context::default();
    let mut shown = String::new();
    for _ in 0..3 {
        let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        let output = run_ui(&context, input, |ctx| crate::app::settings_window::render(&mut app, ctx));
        shown = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(format!("{}\n", text.galley.text())),
                _ => None,
            })
            .collect();
    }
    for text in ["Подключить", "Скопировать код", "C:\\Проекты", "Читать и править файлы в папке"] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    assert!(!shown.contains(&code));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

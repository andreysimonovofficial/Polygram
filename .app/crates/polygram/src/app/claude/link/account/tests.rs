use std::sync::Mutex;

use super::*;

fn device(id: &str, server: bool) -> Device {
    Device { id: id.to_owned(), name: format!("Имя {id}"), server, online: true }
}

/// Два Polygram одного аккаунта. Сервис видит всю переписку и запоминает её.
fn pair() -> (ClaudeLinks, Arc<Mutex<ClaudeLinks>>, Arc<Mutex<String>>) {
    let server = Arc::new(Mutex::new(ClaudeLinks::default()));
    let seen = Arc::new(Mutex::new(String::new()));
    let (other, log) = (server.clone(), seen.clone());
    let api = Api::with_transport(Arc::new(move |path, body| {
        assert_eq!((path, body["to"].as_str()), ("send", Some("server")));
        let text = body["body"].as_str().unwrap();
        let reply = other.lock().unwrap().device_message("laptop", "Имя laptop", text);
        log.lock().unwrap().push_str(&format!("{text}\n{reply}\n"));
        Ok(json!({ "body": reply }))
    }));
    let mut laptop = ClaudeLinks::default();
    laptop.account.api = Some(api);
    laptop.account.listing = Some(Listing {
        email: "a@example.com".to_owned(),
        me: "laptop".to_owned(),
        devices: vec![device("laptop", false), device("server", true)],
    });
    (laptop, server, seen)
}

fn wait(links: &mut ClaudeLinks, done: impl Fn(&ClaudeLinks) -> bool) {
    let ctx = egui::Context::default();
    for _ in 0..200 {
        links.tick_account(&ctx);
        if done(links) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no answer: {}", links.account.notice);
}

/// Человек на ноутбуке нажал «Связать», на сервере появился вопрос.
fn agree_on_laptop(laptop: &mut ClaudeLinks, server: &Mutex<ClaudeLinks>) {
    wait(laptop, |links| links.account.request.as_ref().is_some_and(|request| request.ready));
    laptop.confirm_link();
    wait(laptop, |links| links.account.request.is_none() || server.lock().unwrap().host.asking().is_some());
}

fn ask(links: &mut ClaudeLinks, folder: &str) -> Result<(), String> {
    let connected = links.connected();
    links.account.ask_link("action".to_owned(), "server", folder, ClaudeAccess::Read, connected)
}

#[test]
fn nothing_is_allowed_until_a_person_confirms_and_both_see_one_number() {
    let folder = std::env::temp_dir().to_string_lossy().into_owned();
    let (mut laptop, server, seen) = pair();
    server.lock().unwrap().host.wait_for_first_link();
    ask(&mut laptop, &folder).unwrap();
    wait(&mut laptop, |links| links.account.request.as_ref().is_some_and(|request| request.ready));
    {
        let server = server.lock().unwrap();
        let number = laptop.account.request.as_ref().unwrap().linked.as_ref().unwrap().number.clone();
        assert_eq!(server.host.linked.as_ref().unwrap().1, number);
        assert!(!server.host.enabled && server.host.secret.is_none() && server.host.settings.folders.is_empty());
    }
    assert!(!laptop.connected());

    agree_on_laptop(&mut laptop, &server);
    assert!(!server.lock().unwrap().host.enabled && !laptop.connected(), "нужен ответ на сервере");
    server.lock().unwrap().host.decide(true);
    wait(&mut laptop, |links| links.account.request.is_none());
    let server = server.lock().unwrap();
    assert!(server.host.enabled && server.host.newly_linked);
    assert_eq!(server.host.settings.folders, [folder.clone()]);
    assert_eq!(server.host.settings.access, ClaudeAccess::Read);
    assert!(laptop.secret == server.host.secret);
    assert_eq!(laptop.account.outcome.as_ref().unwrap().1["status"], "completed");
    // Сервис аккаунта не узнаёт ни папку, ни секрет.
    let seen = seen.lock().unwrap();
    let secret = laptop.secret.as_ref().unwrap().stored();
    assert!(!seen.contains(folder.trim_end_matches('\\')) && !secret.split('.').any(|part| seen.contains(part)));
}

#[test]
fn refusal_leaves_no_access() {
    let (mut laptop, server, _) = pair();
    // Сервер не ждёт связи.
    ask(&mut laptop, "C:\\").unwrap();
    wait(&mut laptop, |links| links.account.request.is_none());
    assert_eq!(laptop.account.outcome.take().unwrap().1["status"], "error");

    // Человек отказал.
    server.lock().unwrap().host.wait_for_first_link();
    ask(&mut laptop, "C:\\").unwrap();
    wait(&mut laptop, |links| links.account.request.as_ref().is_some_and(|request| request.ready));
    laptop.account.cancel_request("нет");
    assert_eq!(laptop.account.outcome.take().unwrap().1["status"], "cancelled");
    assert!(!server.lock().unwrap().host.enabled && !laptop.connected());

    // Отказали на сервере.
    ask(&mut laptop, &std::env::temp_dir().to_string_lossy()).unwrap();
    agree_on_laptop(&mut laptop, &server);
    server.lock().unwrap().host.decide(false);
    wait(&mut laptop, |links| links.account.request.is_none());
    let failure = laptop.account.failure.clone().unwrap();
    assert!(failure.contains("Отказать"), "{failure}");
    assert!(!server.lock().unwrap().host.enabled && !laptop.connected());

    // Ноутбук передумал после «Связать»: вопрос на сервере исчезает.
    ask(&mut laptop, &std::env::temp_dir().to_string_lossy()).unwrap();
    agree_on_laptop(&mut laptop, &server);
    laptop.account.cancel_request("нет");
    wait(&mut laptop, |_| server.lock().unwrap().host.asking().is_none());

    // Папки нет: подтверждение не открывает ничего.
    ask(&mut laptop, "C:\\нет такой папки").unwrap();
    wait(&mut laptop, |links| links.account.request.as_ref().is_some_and(|request| request.ready));
    laptop.confirm_link();
    wait(&mut laptop, |links| links.account.request.is_none());
    assert!(!server.lock().unwrap().host.enabled && !laptop.connected());

    for (id, folder) in [("laptop", "C:\\"), ("чужой", "C:\\"), ("server", "папка"), ("server", "")] {
        assert!(laptop.account.ask_link(String::new(), id, folder, ClaudeAccess::Read, false).is_err(), "{id} {folder}");
    }
}

#[test]
fn removed_device_loses_the_claude_code_link() {
    let folder = std::env::temp_dir().to_string_lossy().into_owned();
    let (mut laptop, server, _) = pair();
    server.lock().unwrap().host.wait_for_first_link();
    ask(&mut laptop, &folder).unwrap();
    agree_on_laptop(&mut laptop, &server);
    server.lock().unwrap().host.decide(true);
    wait(&mut laptop, |links| links.account.request.is_none());

    let listing = |ids: &[&str]| Listing { devices: ids.iter().map(|id| device(id, false)).collect(), ..Default::default() };
    let mut server = server.lock().unwrap();
    server.accept(listing(&["laptop", "server"]));
    assert!(server.host.enabled);
    server.accept(listing(&["server"]));
    assert!(!server.host.enabled && server.host.secret.is_none());
    laptop.accept(listing(&["laptop"]));
    assert!(!laptop.connected());
}

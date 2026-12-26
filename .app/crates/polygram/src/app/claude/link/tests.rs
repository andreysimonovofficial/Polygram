use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value as JsonValue};

use super::api::{Api, Device, Failure as ApiFailure, Listing};
use super::client::Failure;
use super::secure::{Envelope, Secret, Side};
use super::ClaudeLinks;

/// Сервис аккаунта: знает устройства и доставляет сообщения серверу.
#[derive(Clone)]
struct Service {
    devices: Arc<Mutex<Vec<Device>>>,
    server: Arc<Mutex<ClaudeLinks>>,
    seen: Arc<Mutex<String>>,
}

fn device(id: &str, server: bool) -> Device {
    Device { id: id.to_owned(), name: format!("Компьютер {id}"), server, online: true }
}

impl Service {
    fn new() -> Self {
        let mut server = ClaudeLinks::default();
        server.set_server(true);
        Self {
            devices: Arc::new(Mutex::new(vec![device("s", true)])),
            server: Arc::new(Mutex::new(server)),
            seen: Arc::default(),
        }
    }

    fn api(&self, me: &str) -> Api {
        let (service, me) = (self.clone(), me.to_owned());
        Api::with_transport(Arc::new(move |path, body| {
            let mut devices = service.devices.lock().unwrap();
            let Some(index) = devices.iter().position(|device| device.id == me) else { return Err(ApiFailure::Removed) };
            match path {
                "list" => Ok(json!({ "email": "a@b.c", "me": me, "devices": *devices })),
                "update" => {
                    devices[index].server = body["server"] == true;
                    Ok(json!({}))
                }
                "remove" => {
                    devices.retain(|device| body["id"] != device.id.as_str());
                    Ok(json!({}))
                }
                _ => {
                    let name = devices[index].name.clone();
                    let online = devices.iter().any(|device| body["to"] == device.id.as_str() && device.online);
                    drop(devices);
                    if !online {
                        return Err(ApiFailure::Other("не в сети".to_owned()));
                    }
                    let message: JsonValue = serde_json::from_str(body["body"].as_str().unwrap()).unwrap();
                    let reply = service.server.lock().unwrap().host.request(&me, &name, &message, Err("нет ключа".to_owned()));
                    service.seen.lock().unwrap().push_str(&format!("{message}{reply}"));
                    Ok(json!({ "body": reply.to_string() }))
                }
            }
        }))
    }

    /// Компьютер, на котором только что вошли в аккаунт.
    fn enter(&self, id: &str) -> ClaudeLinks {
        self.devices.lock().unwrap().push(device(id, false));
        let mut links = ClaudeLinks::default();
        links.account.api = Some(self.api(id));
        links.show();
        self.tick_server();
        settle(&mut links);
        links
    }

    fn tick_server(&self) {
        let listing = Listing { email: String::new(), me: "s".to_owned(), devices: self.devices.lock().unwrap().clone() };
        self.server.lock().unwrap().host.keep_only(&listing.devices);
    }
}

fn settle(links: &mut ClaudeLinks) {
    let context = egui::Context::default();
    for _ in 0..60 {
        links.tick(&context);
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn signing_in_on_both_computers_is_enough() {
    let service = Service::new();
    let mut laptop = service.enter("a");
    assert!(laptop.ready(), "{}", laptop.problem);
    assert_eq!(laptop.server().unwrap().name, "Компьютер s");
    let seen = service.seen.lock().unwrap().clone();
    assert!(!seen.contains("boot") && !seen.contains("info"), "сервис не читает содержимое");

    // Сервер уснул и вернулся: ничего нажимать не нужно.
    service.devices.lock().unwrap()[0].online = false;
    laptop.show();
    settle(&mut laptop);
    assert!(!laptop.ready() && laptop.server().is_some_and(|server| !server.online));
    service.devices.lock().unwrap()[0].online = true;
    laptop.show();
    settle(&mut laptop);
    assert!(laptop.ready());

    laptop.choose(None);
    assert!(laptop.server().is_none() && laptop.remote().is_none());
}

#[test]
fn a_new_computer_waits_until_the_owner_recognises_it() {
    let service = Service::new();
    let mut laptop = service.enter("a");
    let mut stranger = service.enter("b");
    assert!(!stranger.ready() && stranger.problem.contains("Подтвердите"));
    // Себя подтвердить нельзя.
    assert_eq!(stranger.remote().unwrap().approve("b").unwrap_err(), Failure::Waiting);

    laptop.show();
    settle(&mut laptop);
    assert_eq!(laptop.info.as_ref().unwrap().waiting[0].id, "b");
    laptop.approve("b".to_owned());
    settle(&mut laptop);
    settle(&mut stranger);
    assert!(stranger.ready() && laptop.info.as_ref().unwrap().waiting.is_empty());
}

#[test]
fn a_stolen_sign_in_cannot_become_the_first_device_or_the_server() {
    let service = Service::new();
    let mut laptop = service.enter("a");
    // Чужой вошёл в аккаунт, отключил ноутбук и ждёт, что сервер примет его первым.
    service.devices.lock().unwrap().retain(|device| device.id != "a");
    let stranger = service.enter("b");
    assert!(!stranger.ready());
    settle(&mut laptop);
    laptop.show();
    settle(&mut laptop);
    assert!(laptop.remote().is_none() && !laptop.account.notice.is_empty(), "отключённый ноутбук выходит из аккаунта");

    // Чужой назвался сервером, а настоящий отключил: задачи ему не достаются.
    let service = Service::new();
    let mut laptop = service.enter("a");
    *service.devices.lock().unwrap() = vec![device("a", false), device("b", true)];
    laptop.show();
    settle(&mut laptop);
    let server = laptop.server().unwrap();
    assert!(server.id == "s" && !server.online && laptop.remote().is_none());
}

#[test]
fn only_the_computer_itself_becomes_a_server_and_unticking_closes_it() {
    let service = Service::new();
    let laptop = service.enter("a");
    let remote = laptop.remote().unwrap();
    assert!(remote.info().is_ok());
    service.server.lock().unwrap().set_server(false);
    assert!(matches!(remote.info(), Err(Failure::Refused(error)) if error.contains("больше не сервер")));

    // Отметка, поставленная в сервисе аккаунта, ничего не открывает и сама снимается.
    service.devices.lock().unwrap()[1].server = true;
    let mut laptop = laptop;
    laptop.show();
    settle(&mut laptop);
    assert!(!laptop.host.settings.server && !service.devices.lock().unwrap()[1].server);
}

#[test]
fn an_old_or_foreign_command_starts_nothing() {
    let service = Service::new();
    let laptop = service.enter("a");
    let secret: Secret = laptop.secret.clone().unwrap().1;
    let ask = |from: &str, command: JsonValue| {
        let sealed = secret.seal(Side::Asking, "1", &command).unwrap();
        let reply = service.server.lock().unwrap().host.request(from, "", &json!({ "step": "work", "sealed": sealed }), Ok(None));
        serde_json::from_value::<Envelope>(reply["sealed"].clone()).ok().and_then(|sealed| secret.open(Side::Server, &sealed))
    };
    let info = ask("a", json!({ "op": "info" })).unwrap();
    let start = |boot: &JsonValue, folder: &str, session: &str| {
        json!({ "op": "start", "run": "r", "boot": boot, "folder": folder, "access": "read", "prompt": "", "system": "",
            "start": { "kind": "continue", "session": session } })
    };
    let refused = |command: JsonValue| ask("a", command).unwrap()["error"].as_str().unwrap_or_default().to_owned();
    assert!(refused(start(&json!("старый"), "", "1")).contains("перезапустился"));
    assert!(refused(start(&info["boot"], "C:\\нет такой", "1")).contains("на сервере нет"));
    assert!(refused(start(&info["boot"], "", "--resume")).contains("сессии"));
    // Чужое устройство с тем же ключом и повреждённое сообщение ответа не получают.
    assert!(ask("b", json!({ "op": "info" })).is_none());
    assert_eq!(service.server.lock().unwrap().host.running(), 0);
}

#[test]
fn window_shows_devices_without_codes_and_extra_buttons() {
    use crate::app::test_support::{run_ui, test_app, viewport_input};
    let (mut app, directory) = test_app("devices_window");
    let service = Service::new();
    app.claude.links = service.enter("a");
    app.open_settings(crate::app::settings_window::Section::Devices);
    let context = egui::Context::default();
    let mut shown = String::new();
    for _ in 0..3 {
        let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        let output = run_ui(&context, input, |ctx| crate::app::settings_window::render(&mut app, ctx));
        let texts = output.shapes.iter().filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some(format!("{}\n", text.galley.text())),
            _ => None,
        });
        shown = texts.collect();
    }
    for text in ["Компьютер s", "этот компьютер", "Этот компьютер — сервер", "Где работают агенты", "Всё готово"] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    for text in ["Связать", "Разрешить", "код"] {
        assert!(!shown.contains(text), "{text}: {shown}");
    }
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

/// Имена полей видит сервис аккаунта, поэтому список проверяется целиком.
#[test]
fn outside_of_the_envelope_there_are_only_the_step_and_the_number() {
    let sealed = Secret::from_stored(&"07".repeat(32)).unwrap().seal(Side::Asking, "1", &json!({ "prompt": "тайна" })).unwrap();
    let fields: BTreeMap<String, String> = serde_json::from_value(json!(sealed)).unwrap();
    assert_eq!(fields.keys().collect::<Vec<_>>(), ["data", "id"]);
}

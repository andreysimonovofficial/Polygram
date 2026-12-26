//! Аккаунт: вход, устройства владельца и связь ноутбука с сервером одним нажатием.
//!
//! Решение описано в `docs/DECISIONS/ADR-015-account-and-devices.md`.

mod api;
mod sign_in;
mod window;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value as JsonValue};

use api::{Api, Device, Failure, Listing};
pub(super) use window::render;
pub(crate) use window::render_confirmation;

use super::client::{Failure as LinkFailure, Remote};
use super::handshake::{self, Linked};
use super::host::Host;
use super::{store, ClaudeLinks};
use crate::app::claude::ClaudeAccess;
use crate::app::mcp::relay_bridge::{Link, Purpose, RelayBridge};
use crate::app::{autostart, PolygramApp};

const ASK_AGAIN: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 2000 });
const KEY: &str = "ACCOUNT_DEVICE";
/// Номер сервера, с которым связан этот ноутбук.
const SERVER: &str = "ACCOUNT_LINKED_SERVER";

enum Answer {
    SignedIn(Result<String, String>),
    Listed(Result<Listing, Failure>),
    Changed(Result<(), Failure>),
}

enum LinkAnswer {
    Ready(Result<Linked, String>),
    Confirmed(Result<(), String>),
}

/// Что попросили и что покажет окно подтверждения.
pub(super) struct Request {
    action: String,
    server: Device,
    folder: String,
    access: ClaudeAccess,
    /// `None` — устройства уже связаны, меняются только папка и доступ.
    linked: Option<Linked>,
    ready: bool,
    waiting: Option<Receiver<LinkAnswer>>,
    /// Человек передумал: ноутбук больше не спрашивает сервер.
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct Account {
    key: Option<String>,
    listing: Option<Listing>,
    bridge: RelayBridge,
    was: Link,
    waiting: Option<Receiver<Answer>>,
    signing_in: Option<Arc<AtomicBool>>,
    browser: Option<String>,
    /// Список устарел: запросить, как только закончится текущий запрос.
    stale: bool,
    server: Option<String>,
    request: Option<Request>,
    /// Исход для агента: номер действия и результат.
    outcome: Option<(String, JsonValue)>,
    pub(super) notice: String,
    /// Почему последняя связь не создана.
    failure: Option<String>,
    #[cfg(test)]
    api: Option<Api>,
}

fn background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver
}

impl Account {
    fn load(&mut self, ctx: &egui::Context) {
        self.server = store::load(SERVER);
        if let Some(key) = store::load(KEY) {
            self.use_key(ctx, key);
        }
    }

    fn use_key(&mut self, ctx: &egui::Context, key: String) {
        if let Err(error) = self.bridge.start(ctx, Purpose::Account, &key) {
            self.notice = error;
        }
        self.key = Some(key);
        self.stale = true;
    }

    fn api(&self) -> Option<Api> {
        #[cfg(test)]
        if self.api.is_some() {
            return self.api.clone();
        }
        self.key.clone().map(Api::new)
    }

    fn sign_in(&mut self) {
        let started = match sign_in::SignIn::new() {
            Ok(started) => started,
            Err(error) => return self.notice = error,
        };
        self.notice.clear();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.signing_in = Some(cancelled.clone());
        self.browser = Some(started.url.clone());
        let name = std::env::var("COMPUTERNAME").unwrap_or_default();
        self.waiting = Some(background(move || Answer::SignedIn(started.finish(&name, &cancelled))));
    }

    fn cancel_sign_in(&mut self) {
        if let Some(cancelled) = self.signing_in.take() {
            cancelled.store(true, Ordering::Relaxed);
            self.waiting = None;
        }
    }

    /// Забывает аккаунт здесь. Связи, созданные через него, больше не действуют.
    fn forget(&mut self) {
        self.cancel_sign_in();
        self.bridge.stop();
        self.key = None;
        self.listing = None;
        self.waiting = None;
        self.server = None;
        self.cancel_request("Устройство вышло из аккаунта.");
        self.notice = store::delete(KEY).and(store::delete(SERVER)).err().unwrap_or_default();
    }

    fn change(&mut self, work: impl FnOnce(Api) -> Result<(), Failure> + Send + 'static) {
        if let Some(api) = self.api() {
            self.notice.clear();
            self.waiting = Some(background(move || Answer::Changed(work(api))));
        }
    }

    pub(super) fn refresh(&mut self) {
        self.stale = true;
    }

    fn device(&self, id: &str) -> Option<&Device> {
        self.listing.as_ref()?.devices.iter().find(|device| device.id == id)
    }

    /// Просьба человека или агента. Доступа ещё нет: дальше окно с настоящими именами и нажатие.
    fn ask_link(&mut self, action: String, server: &str, folder: &str, access: ClaudeAccess, has_code: bool) -> Result<(), String> {
        let api = self.api().ok_or("Сначала войдите через Google в окне «Claude Code на сервере».")?;
        let listing = self.listing.as_ref().ok_or("Список устройств ещё не получен. Повторите через минуту.")?;
        if server == listing.me {
            return Err("Это устройство нельзя связать с ним самим. Выберите другое из списка.".to_owned());
        }
        let device = self.device(server).cloned().ok_or("Такого устройства в аккаунте нет.")?;
        if !device.online {
            return Err(format!("«{}» не в сети. Откройте на нём Polygram.", device.name));
        }
        let folder = folder.trim();
        if !std::path::Path::new(folder).is_absolute() || folder.chars().any(char::is_control) {
            return Err("Укажите полный путь к папке на сервере, например C:\\Dev\\Проект.".to_owned());
        }
        let known = self.server.as_deref() == Some(server);
        if !known && has_code {
            return Err("Этот ноутбук уже связан с сервером. Сначала отключитесь от него.".to_owned());
        }
        let id = device.id.clone();
        self.failure = None;
        self.request = Some(Request {
            action,
            server: device,
            folder: folder.to_owned(),
            access,
            linked: None,
            ready: known,
            cancelled: Arc::default(),
            waiting: (!known).then(|| background(move || LinkAnswer::Ready(handshake::link(|message| api.send(&id, message))))),
        });
        Ok(())
    }

    fn confirm(&mut self, remote: Option<Remote>) {
        let Some(api) = self.api() else { return };
        let Some(request) = self.request.as_mut().filter(|request| request.ready && request.waiting.is_none()) else { return };
        let allowed = json!({ "op": "allow", "folder": request.folder, "access": request.access });
        let id = request.server.id.clone();
        let sealed = request.linked.as_ref().map(|linked| handshake::confirm(&linked.secret, &allowed));
        let cancelled = request.cancelled.clone();
        request.waiting = Some(background(move || {
            LinkAnswer::Confirmed(match (sealed, remote) {
                (Some(message), _) => message.and_then(|message| wait_for_server(&cancelled, || api.send(&id, &message))),
                (None, Some(remote)) => remote.allow(&allowed).map_err(LinkFailure::text),
                (None, None) => Err("Связь с сервером потеряна. Свяжите устройства заново.".to_owned()),
            })
        }));
    }

    fn cancel_request(&mut self, reason: &str) {
        if let Some(request) = self.request.take() {
            request.cancelled.store(true, Ordering::Relaxed);
            if let (Some(_), Some(api)) = (&request.linked, self.api()) {
                let id = request.server.id.clone();
                std::thread::spawn(move || api.send(&id, &json!({ "step": "cancel" })));
            }
            self.outcome = Some((request.action, json!({ "status": "cancelled", "cancelled": true, "message": reason })));
        }
    }

    fn tick(&mut self, ctx: &egui::Context) -> Option<Answer> {
        if let Some(url) = self.browser.take() {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        if let Some(key) = &self.key {
            if let Err(error) = self.bridge.tick(ctx, Purpose::Account, key) {
                self.notice = error;
            }
        }
        // Пока связи не было, список мог измениться, а это устройство — быть отключено.
        let link = self.bridge.link();
        if link != self.was {
            self.stale |= matches!(link, Link::Connected | Link::Offline);
            self.was = link;
        }
        if self.stale && self.waiting.is_none() {
            self.stale = false;
            if let Some(api) = self.api() {
                self.waiting = Some(background(move || Answer::Listed(api.list())));
            }
        }
        let answer = match self.waiting.as_ref()?.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(200));
                return None;
            }
            Err(TryRecvError::Disconnected) => {
                self.waiting = None;
                return None;
            }
        };
        self.waiting = None;
        Some(answer)
    }

    fn link_answer(&mut self, ctx: &egui::Context) -> Option<LinkAnswer> {
        let request = self.request.as_mut()?;
        let answer = request.waiting.as_ref()?.try_recv();
        if matches!(answer, Err(TryRecvError::Empty)) {
            ctx.request_repaint_after(Duration::from_millis(200));
            return None;
        }
        request.waiting = None;
        Some(answer.unwrap_or_else(|_| LinkAnswer::Confirmed(Err("Связь прервалась. Повторите.".to_owned()))))
    }
}

/// Ждёт, пока на сервере нажмут «Разрешить». Срок ограничивает сам сервер.
/// Ответ мог потеряться по дороге: согласие безопасно прислать ещё раз.
fn wait_for_server(cancelled: &AtomicBool, mut send: impl FnMut() -> Result<JsonValue, String>) -> Result<(), String> {
    let mut failed = false;
    while !cancelled.load(Ordering::Relaxed) {
        match send() {
            Ok(reply) if reply["waiting"] != true => return Ok(()),
            Ok(_) => failed = false,
            Err(error) if failed => return Err(error),
            Err(_) => failed = true,
        }
        std::thread::sleep(ASK_AGAIN);
    }
    Err("Связь отменена.".to_owned())
}

impl ClaudeLinks {
    pub(super) fn load_account(&mut self, ctx: &egui::Context) {
        self.account.load(ctx);
    }

    pub(super) fn tick_account(&mut self, ctx: &egui::Context) {
        match self.account.tick(ctx) {
            Some(Answer::SignedIn(Ok(key))) => {
                self.account.signing_in = None;
                match store::save(KEY, &key) {
                    Ok(()) => {
                        self.account.use_key(ctx, key);
                        self.host.wait_for_first_link();
                    }
                    Err(error) => self.account.notice = error,
                }
            }
            Some(Answer::SignedIn(Err(error))) => {
                self.account.signing_in = None;
                self.account.notice = error;
            }
            Some(Answer::Listed(Ok(listing))) => self.accept(listing),
            Some(Answer::Listed(Err(Failure::Removed)) | Answer::Changed(Err(Failure::Removed))) => self.leave_account(),
            Some(Answer::Listed(Err(error))) => self.account.notice = error.text(),
            Some(Answer::Changed(result)) => {
                self.account.notice = result.err().map(Failure::text).unwrap_or_default();
                self.account.refresh();
            }
            None => {}
        }
        match self.account.link_answer(ctx) {
            Some(LinkAnswer::Ready(Ok(linked))) => {
                if let Some(request) = &mut self.account.request {
                    request.linked = Some(linked);
                    request.ready = true;
                }
            }
            Some(LinkAnswer::Confirmed(Ok(()))) => self.linked(),
            Some(LinkAnswer::Ready(Err(error)) | LinkAnswer::Confirmed(Err(error))) => {
                if let Some(request) = self.account.request.take() {
                    self.account.outcome = Some((request.action, json!({ "status": "error", "error": error })));
                }
                self.account.failure = Some(error);
            }
            None => {}
        }
        if self.host.newly_linked {
            self.host.newly_linked = false;
            // Сервер возвращается на связь после перезагрузки без человека.
            if autostart::available() {
                self.host.notice = autostart::set(true).err().unwrap_or_default();
                self.autostart = Some(autostart::enabled());
            }
            self.account.change(|api| api.mark_server(true));
        }
    }

    /// Отключённое в аккаунте устройство теряет и связь с Claude Code.
    fn accept(&mut self, listing: Listing) {
        let missing = |id: &str| !listing.devices.iter().any(|device| device.id == id);
        if !self.host.settings.linked_device.is_empty() && missing(&self.host.settings.linked_device) {
            self.host.turn_off();
            self.host.notice = "Ноутбук отключён от аккаунта, его доступ закрыт.".to_owned();
        }
        if self.account.server.as_deref().is_some_and(missing) {
            self.unlink();
        }
        self.account.listing = Some(listing);
    }

    fn unlink(&mut self) {
        self.forget();
        self.account.server = None;
        if let Err(error) = store::delete(SERVER) {
            self.account.notice = error;
        }
    }

    fn leave_account(&mut self) {
        if !self.host.settings.linked_device.is_empty() {
            self.host.turn_off();
        }
        if self.account.server.is_some() {
            self.unlink();
        }
        self.host.stop_waiting();
        self.account.forget();
        self.account.notice = Failure::Removed.text();
    }

    fn linked(&mut self) {
        let Some(request) = self.account.request.take() else { return };
        let mut result = json!({
            "status": "completed", "linked": true, "server_id": request.server.id, "server": request.server.name,
            "folder": request.folder, "access": request.access,
        });
        if let Some(linked) = request.linked {
            let saved = store::save(store::LAPTOP, &linked.secret.stored()).and_then(|()| store::save(SERVER, &request.server.id));
            if let Err(error) = saved {
                result = json!({ "status": "error", "error": error });
                self.account.notice = error;
            } else {
                self.secret = Some(linked.secret);
                self.account.server = Some(request.server.id);
            }
        }
        self.account.outcome = Some((request.action, result));
        self.check_soon();
    }

    fn confirm_link(&mut self) {
        let remote = self.remote();
        self.account.confirm(remote);
    }

    /// Сообщение другого устройства этого аккаунта: только создание связи, сервер проверяет его сам.
    fn device_message(&mut self, device: &str, name: &str, body: &str) -> String {
        let message: JsonValue = serde_json::from_str(body).unwrap_or_default();
        self.host
            .link_request(device, name, &message)
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }
}

impl PolygramApp {
    /// Передаёт агенту исход связи, которую решал человек.
    pub(crate) fn tick_account(&mut self, ctx: &egui::Context) {
        self.claude.links.tick_account(ctx);
        if let Some((action, result)) = self.claude.links.account.outcome.take() {
            self.actions.finish_link(&action, result);
        }
    }

    pub(crate) fn account_message(&mut self, params: &JsonValue) -> JsonValue {
        let text = |value: &JsonValue| value.as_str().unwrap_or_default().to_owned();
        if params["kind"] == "changed" {
            self.claude.links.account.refresh();
            return json!({ "body": "{}" });
        }
        let (id, name) = (text(&params["from"]["id"]), text(&params["from"]["name"]));
        json!({ "body": self.claude.links.device_message(&id, &name, &text(&params["body"])) })
    }

    pub(crate) fn list_devices(&mut self) -> Result<JsonValue, String> {
        let account = &mut self.claude.links.account;
        account.refresh();
        let listing = account.listing.as_ref().ok_or("Polygram не вошёл в аккаунт. Попроси человека нажать «Войти через Google» в окне «Claude Code на сервере».")?;
        Ok(json!({ "this_device": listing.me, "linked_server": account.server, "devices": listing.devices }))
    }

    pub(crate) fn request_device_link(&mut self, params: &JsonValue) -> Result<JsonValue, String> {
        let text = |name: &str| params[name].as_str().unwrap_or_default().to_owned();
        let access = match &params["access"] {
            JsonValue::Null => ClaudeAccess::Read,
            value => serde_json::from_value(value.clone()).map_err(|_| "Доступ: read, edit или auto.".to_owned())?,
        };
        let action = self.actions.begin_link()?;
        let has_code = self.claude.links.connected();
        let asked = self.claude.links.account.ask_link(action.clone(), &text("server_id"), &text("folder"), access, has_code);
        if let Err(error) = asked {
            self.actions.finish_link(&action, json!({ "status": "error", "error": error }));
            return Err(error);
        }
        Ok(json!({
            "confirmation_required": true, "action_id": action, "status": "pending",
            "message": "Человек должен нажать «Связать» здесь и, при первой связи, «Разрешить» на сервере. До этого доступа нет.",
        }))
    }
}

#[cfg(test)]
mod tests;

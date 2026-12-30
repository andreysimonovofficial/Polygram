//! Устройства одного аккаунта: вошли на обоих — и агенты одного работают на другом.
//!
//! Устройства находят друг друга сами. Содержимое зашифровано от одного до другого.
//! Решение описано в `docs/DECISIONS/ADR-015-account-and-devices.md`.

mod account;
mod api;
mod client;
mod cloud;
mod drive;
mod drive_files;
mod files;
mod host;
mod keys;
mod map;
mod note_images;
mod secure;
mod sign_in;
mod store;
mod window;

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use serde_json::{json, Value as JsonValue};

use account::{background, ready, Account};
use api::Listing;
pub(super) use client::Remote;
use client::{Failure, Newcomer, ServerInfo};
pub(crate) use cloud::render_internet_backups;
pub(crate) use drive::render_drive;
use host::Host;
use secure::Secret;
pub(crate) use window::{render as render_devices, render_account, render_confirmation};

use crate::app::{autostart, voice::key_store, PolygramApp};

/// Как часто спрашивать сервер, не появился ли новый компьютер.
const CHECK: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(5);

/// Сервер, на котором работают агенты этого компьютера.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Server {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) online: bool,
}

enum Answer {
    Key(String, Result<Secret, String>),
    Info(Result<ServerInfo, Failure>),
}

#[derive(Default)]
pub(super) struct ClaudeLinks {
    host: Host,
    account: Account,
    map: map::SharedMap,
    images: note_images::NoteImages,
    keys: keys::SharedKeys,
    cloud: cloud::Cloud,
    drive: drive::Drive,
    /// Ключ сервера, с которым этот компьютер уже познакомился.
    secret: Option<(String, Secret)>,
    info: Option<ServerInfo>,
    waiting: Option<Receiver<Answer>>,
    next: Option<Instant>,
    /// Почему сервер на связи, но поручения не принимает.
    problem: String,
}

fn secret_name(server: &str) -> String {
    format!("DEVICE_TO_{server}")
}

impl ClaudeLinks {
    pub(super) fn show(&mut self) {
        self.account.refresh();
        self.next = None;
    }

    /// Сервер сейчас работает по просьбе другого устройства.
    pub(super) fn working(&self) -> bool {
        self.host.running() > 0
    }

    /// Сервер, которому поручают работу. `None` — агенты работают на этом компьютере.
    pub(super) fn work_server(&self) -> Option<Server> {
        self.server().filter(|_| !self.host.settings.here)
    }

    /// Сервер с общей картой. Она одна, где бы ни работали агенты.
    pub(super) fn server(&self) -> Option<Server> {
        let known = self
            .host
            .settings
            .known
            .clone()
            .filter(|_| self.account.signed_in())?;
        let online = match self.account.device(&known.id) {
            // Человек снял с него галочку «Это сервер».
            Some(device) if !device.server => return None,
            Some(device) => device.online && self.account.online(),
            None => false,
        };
        Some(Server {
            id: known.id,
            name: known.name,
            online,
        })
    }

    /// Почему задача ещё не началась.
    pub(super) fn why_waiting(&self) -> &'static str {
        if self.server().is_some_and(|server| server.online) {
            "Соединяюсь с сервером…"
        } else {
            "Сервер не в сети, задача ждёт его…"
        }
    }

    pub(super) fn remote(&self) -> Option<Remote> {
        let server = self.server().filter(|server| server.online)?;
        let (_, secret) = self.secret.as_ref().filter(|(id, _)| *id == server.id)?;
        let api = self.account.api()?;
        Some(Remote::new(
            secret.clone(),
            std::sync::Arc::new(move |message| api.send(&server.id, message)),
            self.map.shared_id().to_owned(),
        ))
    }

    /// Карта этого компьютера и сервера одна и та же.
    pub(super) fn map_is_shared(&self) -> bool {
        !self.map.shared_id().is_empty()
    }

    /// Аккаунт потерял связь с интернетом.
    pub(crate) fn lost(&self) -> bool {
        self.account.lost()
    }

    /// Сервер на связи и узнал этот компьютер.
    pub(super) fn ready(&self) -> bool {
        self.info.is_some() && self.remote().is_some()
    }

    /// `None` — работать на этом компьютере.
    fn choose(&mut self, server: Option<Newcomer>) {
        self.host.settings.here = server.is_none();
        if server.is_some() {
            self.host.settings.known = server;
        }
        self.host.save();
        self.info = None;
        self.problem.clear();
        self.next = None;
    }

    fn set_server(&mut self, server: bool) {
        self.host.set_server(server);
        // Сервер возвращается на связь после перезагрузки без человека.
        if server && autostart::available() {
            self.host.notice = autostart::set(true).err().unwrap_or_default();
        }
        self.account.refresh();
    }

    fn tick(&mut self, ctx: &egui::Context) {
        self.host.advance();
        match self.account.tick(ctx) {
            Some(Ok(listing)) => self.accept(&listing),
            Some(Err(())) => {
                self.host.keep_only(&[]);
                self.forget_server();
                self.account.forget();
                self.account.notice = api::Failure::Removed.text();
            }
            None => {}
        }
        match ready(ctx, &mut self.waiting) {
            Some(Answer::Key(server, Ok(secret))) => {
                self.problem = store::save(&secret_name(&server), &secret.stored())
                    .err()
                    .unwrap_or_default();
                self.secret = Some((server, secret));
                self.next = None;
            }
            Some(Answer::Key(_, Err(error)) | Answer::Info(Err(Failure::Offline(error)))) => {
                self.info = None;
                self.problem = error;
            }
            Some(Answer::Info(Ok(info))) => {
                self.info = Some(info);
                self.problem.clear();
                self.next = Some(Instant::now() + CHECK);
            }
            Some(Answer::Info(Err(error))) => {
                self.info = None;
                if error == Failure::Unknown {
                    self.forget_server();
                }
                self.problem = error.text();
            }
            None => {}
        }
        self.meet(ctx);
    }

    /// Знакомится с сервером сам, как только оба на связи.
    fn meet(&mut self, ctx: &egui::Context) {
        let Some(server) = self
            .server()
            .filter(|server| server.online && self.waiting.is_none())
        else {
            return;
        };
        if self.next.is_some_and(|next| Instant::now() < next) {
            return ctx.request_repaint_after(RETRY);
        }
        self.next = Some(Instant::now() + if cfg!(test) { Duration::ZERO } else { RETRY });
        if self.secret.as_ref().is_none_or(|(id, _)| *id != server.id) {
            self.info = None;
            self.secret = store::load(&secret_name(&server.id))
                .as_deref()
                .and_then(Secret::from_stored)
                .map(|secret| (server.id.clone(), secret));
        }
        self.waiting = if let Some(remote) = self.remote() {
            Some(background(move || Answer::Info(remote.info())))
        } else {
            self.account.api().map(|api| {
                background(move || {
                    let key = secure::ask_key(|message| {
                        let reply = api.send(&server.id, message)?;
                        reply["error"]
                            .as_str()
                            .map_or(Ok(reply.clone()), |error| Err(error.to_owned()))
                    });
                    Answer::Key(server.id, key)
                })
            })
        };
    }

    fn forget_server(&mut self) {
        self.info = None;
        if let Some((server, _)) = self.secret.take() {
            self.problem = store::delete(&secret_name(&server))
                .err()
                .unwrap_or_default();
        }
    }

    fn accept(&mut self, listing: &Listing) {
        self.host.keep_only(&listing.devices);
        if self
            .secret
            .as_ref()
            .is_some_and(|(id, _)| self.account.device(id).is_none())
        {
            self.forget_server();
        }
        // Отметку «сервер» ставит только сам компьютер, сервис лишь показывает её остальным.
        let mine = self.host.settings.server;
        if self
            .account
            .device(&listing.me)
            .is_some_and(|me| me.server != mine)
        {
            self.account.change(move |api| api.mark_server(mine));
        }
        // Первый сервер выбирается сам, дальше решает человек. Сам сервер работу никому не передаёт.
        let settings = &mut self.host.settings;
        if settings.known.is_none() && !mine {
            let server = listing
                .devices
                .iter()
                .find(|device| device.server && device.id != listing.me);
            if let Some(server) = server {
                settings.known = Some(Newcomer {
                    id: server.id.clone(),
                    name: server.name.clone(),
                });
                self.host.save();
            }
        }
        self.next = None;
        self.map.wake();
    }

    /// Владелец узнал новый компьютер.
    fn approve(&mut self, id: String) {
        if let Some(remote) = self.remote() {
            if let Some(info) = &mut self.info {
                info.waiting.clear();
            }
            self.waiting = Some(background(move || Answer::Info(remote.approve(&id))));
        }
    }
}

impl super::ClaudeState {
    /// Восстанавливает связь при запуске приложения.
    pub(crate) fn load_link(&mut self, ctx: &egui::Context) {
        self.links.host.load();
        self.links.account.load(ctx);
        self.links.map.load();
        // Ключи прежней связи по коду больше не нужны.
        for old in [
            "CLAUDE_SERVER_HOST",
            "CLAUDE_SERVER_LAPTOP",
            "ACCOUNT_LINKED_SERVER",
        ] {
            let _ = store::delete(old);
        }
    }

    /// Карту обновляет сервер: второй такой же запрос с этого компьютера не нужен.
    pub(crate) fn server_refreshes_sources(&self) -> bool {
        self.links.ready()
    }

    /// Процессы, у которых готов Запрос, запускает один компьютер: сервер общей карты, а без него — этот.
    pub(crate) fn starts_processes(&self) -> bool {
        self.is_server() || !self.links.map_is_shared() || self.links.server().is_none()
    }

    /// Этот компьютер работает сервером для других устройств аккаунта.
    pub(crate) fn is_server(&self) -> bool {
        self.links.host.settings.server
    }

    #[cfg(test)]
    pub(crate) fn become_server_for_tests(&mut self) {
        self.links.host.settings.server = true;
    }

    #[cfg(test)]
    pub(super) fn sleeping_server_for_tests(&mut self) {
        let device = |id: &str, server| api::Device {
            id: id.to_owned(),
            name: id.to_owned(),
            server,
            online: !server,
        };
        self.links.host.settings.known = Some(Newcomer {
            id: "СЕРВЕР".to_owned(),
            name: "СЕРВЕР".to_owned(),
        });
        self.links.account.listing = Some(Listing {
            me: "НОУТБУК".to_owned(),
            devices: vec![device("НОУТБУК", false), device("СЕРВЕР", true)],
            ..Default::default()
        });
    }

    pub(crate) fn signed_in(&self) -> bool {
        self.links.account.signed_in()
    }

    pub(crate) fn works_on_server(&self) -> bool {
        self.links.work_server().is_some()
    }

    fn other_server(&self) -> Option<Newcomer> {
        let known = self.links.server().map(|server| Newcomer {
            id: server.id,
            name: server.name,
        });
        let listing = self.links.account.listing.as_ref()?;
        let first = || {
            listing
                .devices
                .iter()
                .find(|device| device.server && device.id != listing.me)
        };
        known.or_else(|| {
            first().map(|device| Newcomer {
                id: device.id.clone(),
                name: device.name.clone(),
            })
        })
    }

    /// Сервер, на который можно отдать работу агентов.
    pub(crate) fn first_server(&self) -> Option<String> {
        self.other_server().map(|server| server.name)
    }

    pub(crate) fn work_on_server(&mut self, on: bool) -> Result<(), String> {
        let server = self.other_server();
        if on && server.is_none() {
            return Err("ни один компьютер не отмечен сервером".to_owned());
        }
        self.links.choose(server.filter(|_| on));
        Ok(())
    }

    pub(crate) fn check_internet_backups(&mut self) {
        self.links.cloud.next = None;
    }

    pub(crate) fn tick_link(&mut self, ctx: &egui::Context) {
        self.links.tick(ctx);
    }
}

impl PolygramApp {
    pub(crate) fn account_message(&mut self, params: &JsonValue) -> JsonValue {
        if params["kind"] == "changed" {
            self.claude.links.account.refresh();
            return json!({ "body": "{}" });
        }
        let text = |value: &JsonValue| value.as_str().unwrap_or_default().to_owned();
        let message: JsonValue = serde_json::from_str(&text(&params["body"])).unwrap_or_default();
        let key = self.claude_key();
        let from = &params["from"];
        let device = text(&from["id"]);
        // Сервер говорит, что карта изменилась: пора её забрать.
        if message["step"] == "changed" {
            if self
                .claude
                .links
                .server()
                .is_some_and(|server| server.id == device)
            {
                self.claude.links.map.wake();
                self.claude.links.keys.wake();
            }
            return json!({ "body": "{}" });
        }
        let mut host = std::mem::take(&mut self.claude.links.host);
        let name = text(&from["name"]);
        let reply = host.request(&device, &name, &message, key, &mut |device, command| {
            self.map_command(device, command)
        });
        self.claude.links.host = host;
        json!({ "body": reply.to_string() })
    }

    pub(crate) fn list_devices(&mut self) -> Result<JsonValue, String> {
        let links = &mut self.claude.links;
        links.account.refresh();
        let server = links.work_server().map(|server| server.id);
        let listing = links.account.listing.as_ref().ok_or("Polygram не вошёл в аккаунт. Попроси человека нажать «Войти через Google» в разделе «Настройки → Устройства».")?;
        Ok(json!({
            "this_device": listing.me, "agents_work_on": server.unwrap_or_else(|| listing.me.clone()), "devices": listing.devices,
        }))
    }

    /// Ключ API, если работа оплачивается им, а не подпиской.
    pub(crate) fn claude_key(&self) -> Result<Option<String>, String> {
        if !self.sidebar.claude_own_key {
            return Ok(None);
        }
        key_store::load_claude_key()
            .ok_or_else(|| super::run::NO_KEY.to_owned())
            .map(Some)
    }
}

#[cfg(test)]
mod tests;

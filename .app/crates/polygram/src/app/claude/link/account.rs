//! Вход в аккаунт и список устройств владельца.
//!
//! Решение описано в `docs/DECISIONS/ADR-015-account-and-devices.md`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use super::api::{Api, Device, Failure, Listing};
use super::{sign_in, store};
use crate::app::mcp::relay_bridge::{Link, Purpose, RelayBridge};

const KEY: &str = "ACCOUNT_DEVICE";

pub(super) enum Answer {
    SignedIn(Result<String, String>),
    Listed(Result<Listing, Failure>),
    Changed(Result<(), Failure>),
}

#[derive(Default)]
pub(super) struct Account {
    key: Option<String>,
    pub(super) listing: Option<Listing>,
    bridge: RelayBridge,
    was: Link,
    waiting: Option<Receiver<Answer>>,
    signing_in: Option<Arc<AtomicBool>>,
    browser: Option<String>,
    /// Список устарел: запросить, как только закончится текущий запрос.
    stale: bool,
    /// Спрашиваем, точно ли выйти.
    pub(super) leaving: bool,
    pub(super) notice: String,
    #[cfg(test)]
    pub(super) api: Option<Api>,
}

pub(super) fn background<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver
}

/// Готовый ответ фоновой работы; оборванная просто освобождает место.
pub(super) fn ready<T>(ctx: &egui::Context, waiting: &mut Option<Receiver<T>>) -> Option<T> {
    let answer = waiting.as_ref()?.try_recv();
    if matches!(answer, Err(TryRecvError::Empty)) {
        ctx.request_repaint_after(Duration::from_millis(200));
        return None;
    }
    *waiting = None;
    answer.ok()
}

impl Account {
    pub(super) fn load(&mut self, ctx: &egui::Context) {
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

    pub(super) fn api(&self) -> Option<Api> {
        #[cfg(test)]
        if self.api.is_some() {
            return self.api.clone();
        }
        self.key.clone().map(Api::new)
    }

    pub(super) fn signed_in(&self) -> bool {
        self.key.is_some() || self.listing.is_some()
    }

    pub(super) fn signing_in(&self) -> bool {
        self.signing_in.is_some()
    }

    pub(super) fn busy(&self) -> bool {
        self.waiting.is_some()
    }

    /// Есть ли у этого компьютера связь с сервисом аккаунта.
    pub(super) fn online(&self) -> bool {
        cfg!(test) || self.bridge.link() == Link::Connected
    }

    /// Связь была нужна и пропала: без входа в аккаунт терять нечего.
    pub(super) fn lost(&self) -> bool {
        self.key.is_some() && self.bridge.link() == Link::Offline
    }

    pub(super) fn sign_in(&mut self) {
        let started = match sign_in::SignIn::new() {
            Ok(started) => started,
            Err(error) => return self.notice = error,
        };
        self.notice.clear();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.signing_in = Some(cancelled.clone());
        self.browser = Some(started.url.clone());
        let name = std::env::var("COMPUTERNAME").unwrap_or_default();
        self.waiting = Some(background(move || {
            Answer::SignedIn(started.finish(&name, &cancelled))
        }));
    }

    pub(super) fn cancel_sign_in(&mut self) {
        if let Some(cancelled) = self.signing_in.take() {
            cancelled.store(true, Ordering::Relaxed);
            self.waiting = None;
        }
    }

    pub(super) fn forget(&mut self) {
        self.cancel_sign_in();
        self.leaving = false;
        self.bridge.stop();
        self.key = None;
        self.listing = None;
        self.waiting = None;
        self.notice = store::delete(KEY).err().unwrap_or_default();
    }

    pub(super) fn change(
        &mut self,
        work: impl FnOnce(Api) -> Result<(), Failure> + Send + 'static,
    ) {
        if let Some(api) = self.api().filter(|_| self.waiting.is_none()) {
            self.notice.clear();
            self.waiting = Some(background(move || Answer::Changed(work(api))));
        }
    }

    pub(super) fn refresh(&mut self) {
        self.stale = true;
    }

    pub(super) fn device(&self, id: &str) -> Option<&Device> {
        self.listing
            .as_ref()?
            .devices
            .iter()
            .find(|device| device.id == id)
    }

    /// Возвращает новый список устройств или отказ сервиса: устройство отключили.
    pub(super) fn tick(&mut self, ctx: &egui::Context) -> Option<Result<Listing, ()>> {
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
        match ready(ctx, &mut self.waiting)? {
            Answer::SignedIn(result) => {
                self.signing_in = None;
                match result.and_then(|key| store::save(KEY, &key).map(|()| key)) {
                    Ok(key) => self.use_key(ctx, key),
                    Err(error) => self.notice = error,
                }
            }
            Answer::Listed(Ok(listing)) => {
                self.notice.clear();
                self.listing = Some(listing.clone());
                return Some(Ok(listing));
            }
            Answer::Listed(Err(Failure::Removed)) | Answer::Changed(Err(Failure::Removed)) => {
                return Some(Err(()))
            }
            Answer::Listed(Err(error)) => self.notice = error.text(),
            Answer::Changed(result) => {
                self.notice = result.err().map(Failure::text).unwrap_or_default();
                self.refresh();
            }
        }
        None
    }
}

//! Claude Code на сервере пользователя: ноутбук поручает работу через `agent.polygram.id`.
//!
//! Подключается только закреплённый ноутбук, содержимое зашифровано от него до сервера.
//! Решение описано в `docs/DECISIONS/ADR-014-claude-code-on-server.md`.

mod account;
mod client;
mod handshake;
mod host;
mod secure;
mod store;
mod window;

use std::sync::mpsc::{channel, Receiver};

pub(super) use client::Remote;
use client::{Failure, ServerInfo};
use host::Host;
use secure::Secret;
pub(crate) use account::render_confirmation;
pub(crate) use window::render as render_window;

use crate::app::{autostart, voice::key_store, PolygramApp};

enum Answer {
    Paired(Result<Secret, String>),
    Info(Result<ServerInfo, Failure>),
}

/// Связь этого Polygram с сервером и, если разрешено, с ноутбуком.
#[derive(Default)]
pub(super) struct ClaudeLinks {
    pub(super) open: bool,
    host: Host,
    account: account::Account,
    /// Секрет закреплённого ноутбука.
    secret: Option<Secret>,
    pub(super) info: Option<ServerInfo>,
    waiting: Option<Receiver<Answer>>,
    code_input: String,
    notice: String,
    /// Открывается ли Polygram вместе с Windows; `None` — запуск из репозитория.
    autostart: Option<bool>,
}

impl ClaudeLinks {
    pub(super) fn connected(&self) -> bool {
        self.secret.is_some()
    }

    pub(super) fn remote(&self) -> Option<Remote> {
        self.secret.clone().map(Remote::new)
    }

    /// Сервер сейчас работает по просьбе ноутбука.
    pub(super) fn working(&self) -> bool {
        self.open || self.host.running() > 0
    }

    pub(super) fn show(&mut self) {
        self.open = true;
        self.notice.clear();
        self.autostart = autostart::available().then(autostart::enabled);
        self.check();
    }

    /// Спрашивает сервер, на связи ли он и какие папки разрешены.
    pub(super) fn check(&mut self) {
        let Some(remote) = self.remote().filter(|_| self.waiting.is_none()) else { return };
        self.ask(move || Answer::Info(remote.info()));
    }

    /// Сервер только что получил связь и ещё выходит в интернет.
    fn check_soon(&mut self) {
        let Some(remote) = self.remote() else { return };
        self.ask(move || {
            let mut info = remote.info();
            for _ in 0..5 {
                if !matches!(info, Err(Failure::Offline(_))) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
                info = remote.info();
            }
            Answer::Info(info)
        });
    }

    fn pair(&mut self) {
        let Some(secret) = Secret::from_code(&self.code_input) else {
            self.notice = "Это не код подключения. Скопируйте его на сервере целиком.".to_owned();
            return;
        };
        self.notice.clear();
        self.ask(move || Answer::Paired(Remote::new(secret).pair()));
    }

    fn ask(&mut self, work: impl FnOnce() -> Answer + Send + 'static) {
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(work());
        });
        self.waiting = Some(receiver);
    }

    fn forget(&mut self) {
        self.secret = None;
        self.info = None;
        self.waiting = None;
        self.notice = store::delete(store::LAPTOP).err().unwrap_or_default();
    }

    fn tick(&mut self, ctx: &egui::Context) {
        self.host.tick(ctx);
        let Some(waiting) = &self.waiting else { return };
        let answer = match waiting.try_recv() {
            Ok(answer) => answer,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                return ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return self.waiting = None,
        };
        self.waiting = None;
        match answer {
            Answer::Paired(Ok(secret)) => {
                self.notice = store::save(store::LAPTOP, &secret.stored()).err().unwrap_or_default();
                self.secret = Some(secret);
                self.code_input.clear();
                self.check();
            }
            Answer::Paired(Err(error)) => self.notice = error,
            Answer::Info(Ok(info)) => {
                self.info = Some(info);
                self.notice.clear();
            }
            Answer::Info(Err(error)) => {
                self.info = None;
                self.notice = error.text();
            }
        }
    }
}

impl super::ClaudeState {
    /// Восстанавливает связь при запуске приложения.
    pub(crate) fn load_link(&mut self, ctx: &egui::Context) {
        self.links.host.load(ctx);
        self.links.load_account(ctx);
        let saved = store::load(store::LAPTOP);
        self.links.secret = saved.as_deref().and_then(Secret::from_stored).filter(|secret| secret.device.is_some());
    }

    /// Это устройство связано с ноутбуком через аккаунт и работает для него сервером.
    pub(crate) fn is_server(&self) -> bool {
        self.links.host.enabled && !self.links.host.settings.linked_device.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn become_server_for_tests(&mut self) {
        self.links.host.enabled = true;
        self.links.host.settings.linked_device = "laptop".to_owned();
    }

    pub(crate) fn tick_link(&mut self, ctx: &egui::Context) {
        self.links.tick(ctx);
    }
}

impl PolygramApp {
    pub(crate) fn answer_claude_link(&mut self, body: &str) -> String {
        let key = self.claude_key();
        self.claude.links.host.answer(body, key)
    }

    /// Ключ API, если работа оплачивается им, а не подпиской.
    pub(super) fn claude_key(&self) -> Result<Option<String>, String> {
        if !self.sidebar.claude_own_key {
            return Ok(None);
        }
        key_store::load_claude_key().ok_or_else(|| super::run::NO_KEY.to_owned()).map(Some)
    }
}

#[cfg(test)]
mod tests;

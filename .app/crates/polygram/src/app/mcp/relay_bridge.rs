//! Мост `polygram-mcp`, который сам держит связь с ретранслятором и не открывает портов.

use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::agent::{bridge_path, connection_path};
use crate::app::paths;

const RESTART_DELAY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Link {
    #[default]
    Off,
    Connecting,
    Connected,
    Offline,
    Replaced,
}

/// Кому мост отдаёт команды из интернета.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    Map,
    /// Устройство аккаунта: команды агентов карте и сообщения других устройств.
    Account,
}

impl Purpose {
    fn argument(self) -> &'static str {
        match self {
            Self::Map => "--relay",
            Self::Account => "--account-relay",
        }
    }
}

#[derive(Default)]
pub(crate) struct RelayBridge {
    link: Arc<Mutex<Link>>,
    child: Option<Child>,
    restart_at: Option<Instant>,
}

impl RelayBridge {
    pub(crate) fn link(&self) -> Link {
        self.link.lock().map(|link| *link).unwrap_or_default()
    }

    /// Поднимает мост снова, если он завершился. Замещённый другим Polygram не спорит за связь.
    pub(crate) fn tick(
        &mut self,
        ctx: &egui::Context,
        purpose: Purpose,
        key: &str,
    ) -> Result<(), String> {
        if self.link() == Link::Replaced {
            return Ok(());
        }
        let Some(child) = &mut self.child else {
            if self.restart_at.is_some_and(|at| Instant::now() >= at) {
                return self.start(ctx, purpose, key);
            }
            return Ok(());
        };
        if matches!(child.try_wait(), Ok(Some(_))) && self.link() != Link::Replaced {
            self.child = None;
            self.restart_at = Some(Instant::now() + RESTART_DELAY);
            ctx.request_repaint_after(RESTART_DELAY);
        }
        Ok(())
    }

    pub(crate) fn start(
        &mut self,
        ctx: &egui::Context,
        purpose: Purpose,
        key: &str,
    ) -> Result<(), String> {
        self.stop();
        // Своя ячейка состояния у каждого моста: прежний уже не изменит новую.
        self.link = Arc::new(Mutex::new(Link::Connecting));
        let link = self.link.clone();
        let started = paths::hidden_command(&bridge_path().to_string_lossy())
            .arg(purpose.argument())
            .env("POLYGRAM_RELAY_KEY", key)
            .env("POLYGRAM_MCP_CONNECTION", connection_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match started {
            Ok(child) => child,
            Err(error) => {
                self.restart_at = Some(Instant::now() + RESTART_DELAY);
                return Err(format!("Мост не запустился: {error}"));
            }
        };
        let output = child.stdout.take();
        self.child = Some(child);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for line in output
                .into_iter()
                .flat_map(|output| BufReader::new(output).lines())
            {
                let state = match line.as_deref() {
                    Ok("connected") => Link::Connected,
                    Ok("replaced") => Link::Replaced,
                    _ => Link::Offline,
                };
                if let Ok(mut link) = link.lock() {
                    *link = state;
                }
                ctx.request_repaint();
            }
            if let Ok(mut link) = link.lock() {
                if *link != Link::Replaced {
                    *link = Link::Offline;
                }
            }
            ctx.request_repaint();
        });
        Ok(())
    }

    pub(crate) fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.restart_at = None;
        self.link = Arc::default();
    }
}

impl Drop for RelayBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

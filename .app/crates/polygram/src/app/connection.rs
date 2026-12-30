//! «Соединение прервано»: Windows осталась без сети или аккаунт Polygram потерял связь.

use std::time::{Duration, Instant};

use egui::{Align2, Color32, Context, CornerRadius, Frame, Id, Margin, Order, RichText, Stroke};

use super::sidebar::style;
use super::PolygramApp;

pub(crate) const LOST: &str = "Соединение прервано";
/// Короткий обрыв восстанавливается сам, о нём не сообщают.
const PATIENCE: Duration = Duration::from_secs(3);
const CHECK: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct Connection {
    checked: Option<Instant>,
    network: bool,
    lost: Option<Instant>,
}

impl Connection {
    /// Видна ли надпись. `account` — потерял ли связь аккаунт.
    fn shows(&mut self, now: Instant, account: bool, network: impl FnOnce() -> bool) -> bool {
        if self
            .checked
            .is_none_or(|checked| now.duration_since(checked) >= CHECK)
        {
            self.network = network();
            self.checked = Some(now);
        }
        if self.network && !account {
            self.lost = None;
            return false;
        }
        now.duration_since(*self.lost.get_or_insert(now)) >= PATIENCE
    }
}

/// Есть ли у Windows хоть одна сеть. Запросов в интернет не делает.
#[cfg(windows)]
fn has_network() -> bool {
    #[link(name = "wininet")]
    unsafe extern "system" {
        fn InternetGetConnectedState(flags: *mut u32, reserved: u32) -> i32;
    }
    let mut flags = 0;
    unsafe { InternetGetConnectedState(&mut flags, 0) != 0 }
}

#[cfg(not(windows))]
fn has_network() -> bool {
    true
}

impl PolygramApp {
    pub(crate) fn render_connection(&mut self, ctx: &Context) {
        let account = self.claude.link_lost();
        if self.connection.shows(Instant::now(), account, has_network) {
            pill(ctx);
        }
    }
}

/// Надпись внизу по центру: видна над картой и над развёрнутым чатом, нажатиям не мешает.
pub(super) fn pill(ctx: &Context) {
    egui::Area::new(Id::unique("connection_lost"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, [0.0, -24.0])
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(Color32::from_rgb(0x1e, 0x1e, 0x1e))
                .stroke(Stroke::new(1.0, style::BORDER_FOCUS))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(LOST)
                            .font(style::medium(14.0))
                            .color(style::TEXT),
                    )
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_connection_is_named_until_it_returns() {
        let (mut connection, start) = (Connection::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        assert!(!connection.shows(at(0), false, || true));
        assert!(!connection.shows(at(2), false, || false), "короткий обрыв");
        assert!(connection.shows(at(6), false, || false));
        assert!(!connection.shows(at(9), false, || true));
        assert!(!connection.shows(at(10), true, || true));
        assert!(
            connection.shows(at(14), true, || true),
            "сеть есть, но аккаунт без связи"
        );
    }
}

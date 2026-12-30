//! Установка Claude Code кнопкой: официальный установщик Anthropic без окна PowerShell.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use super::super::run::stop;
use crate::app::paths;

pub(super) const COMMAND: &str = "irm https://claude.ai/install.ps1 | iex";
const FAILED: &str = "Claude Code не установился. ";

pub(super) struct Install {
    child: Child,
    /// Что установщик написал об ошибке; приходит, когда он закончил.
    errors: Receiver<String>,
}

impl Install {
    pub(super) fn start() -> Result<Self, String> {
        let mut command = paths::hidden_command("powershell");
        // Без остановки на ошибке PowerShell закончил бы неудачу как успех.
        let script = format!("$ErrorActionPreference = 'Stop'; {COMMAND}");
        command.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ]);
        Self::spawn(command)
    }

    fn spawn(mut command: Command) -> Result<Self, String> {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("{FAILED}{error}"))?;
        let output = child.stderr.take();
        let (sender, errors) = channel();
        std::thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(mut output) = output {
                let _ = output.read_to_end(&mut text);
            }
            let _ = sender.send(String::from_utf8_lossy(&text).into_owned());
        });
        Ok(Self { child, errors })
    }

    /// `None`, пока установка идёт.
    pub(super) fn poll(&mut self) -> Option<Result<(), String>> {
        let reason = match self.errors.try_recv() {
            Ok(reason) => reason,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => String::new(),
        };
        if self.child.wait().is_ok_and(|status| status.success()) {
            return Some(Ok(()));
        }
        let reason: String = reason
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(300)
            .collect();
        Some(Err(format!(
            "{FAILED}{}",
            if reason.is_empty() {
                "Проверьте интернет и попробуйте ещё раз."
            } else {
                &reason
            }
        )))
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        stop(&mut self.child);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn result(script: &str) -> Result<(), String> {
        let mut command = paths::hidden_command("powershell");
        command.args(["-NoProfile", "-Command", script]);
        let (mut install, started) = (Install::spawn(command).expect("start"), Instant::now());
        while started.elapsed() < Duration::from_secs(30) {
            if let Some(result) = install.poll() {
                return result;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("установка не закончилась");
    }

    #[test]
    fn installation_reports_success_and_the_reason_of_a_failure() {
        assert_eq!(result("exit 0"), Ok(()));
        let reason = result("[Console]::Error.WriteLine('no network'); exit 1").unwrap_err();
        assert!(reason.contains("no network"), "{reason}");
        assert!(result("exit 1").unwrap_err().contains("интернет"));
    }
}

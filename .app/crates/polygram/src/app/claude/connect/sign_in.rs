//! Вход, который ведёт сам Claude Code: команда `claude auth login` без окна консоли.
//!
//! В консоли причина сбоя исчезала вместе с окном. Здесь Polygram читает только сообщения
//! программы: ни пароля, ни сохранённого входа среди них нет.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use super::own_account;
use crate::app::{claude::run::stop, paths};

const SAVED: &str = "Login successful";
const FAILED: &str = "Вход не завершён. ";

#[derive(Debug, PartialEq)]
enum Line {
    Url(String),
    Saved,
    /// Программа закончила вывод; здесь то, что она написала об ошибке.
    End(String),
}

#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Saved,
    Finished(Result<(), String>),
}

pub(super) struct SignIn {
    /// Страница входа: на случай, если браузер не открылся.
    pub(super) url: Option<String>,
    saved: bool,
    child: Child,
    lines: Receiver<Line>,
}

impl SignIn {
    pub(super) fn start(program: &Path) -> Result<Self, String> {
        let mut command = paths::hidden_command(&program.to_string_lossy());
        command.args(["auth", "login"]);
        own_account(&mut command, None);
        Self::spawn(command)
    }

    fn spawn(mut command: std::process::Command) -> Result<Self, String> {
        // Ввод остаётся открытым, пока жив `child`: закрытый означал бы отказ от входа.
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("Вход не начался: {error}"))?;
        let (output, errors) = (child.stdout.take(), child.stderr.take());
        let (sender, lines) = channel();
        let errors = std::thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(mut errors) = errors {
                let _ = errors.read_to_end(&mut text);
            }
            String::from_utf8_lossy(&text).into_owned()
        });
        std::thread::spawn(move || {
            for line in output
                .into_iter()
                .flat_map(|output| BufReader::new(output).lines())
            {
                let Ok(line) = line else { break };
                if let Some(line) = parse(&line) {
                    let _ = sender.send(line);
                }
            }
            let _ = sender.send(Line::End(errors.join().unwrap_or_default()));
        });
        Ok(Self {
            url: None,
            saved: false,
            child,
            lines,
        })
    }

    pub(super) fn poll(&mut self) -> Option<Step> {
        loop {
            let reason = match self.lines.try_recv() {
                Ok(Line::Url(url)) => {
                    self.url = Some(url);
                    continue;
                }
                Ok(Line::Saved) => {
                    self.saved = true;
                    return Some(Step::Saved);
                }
                Ok(Line::End(reason)) => reason,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => String::new(),
            };
            let succeeded = self.saved || self.child.wait().is_ok_and(|status| status.success());
            return Some(Step::Finished(if succeeded {
                Ok(())
            } else {
                Err(explain(&reason))
            }));
        }
    }
}

impl Drop for SignIn {
    fn drop(&mut self) {
        stop(&mut self.child);
    }
}

fn parse(line: &str) -> Option<Line> {
    if line.contains(SAVED) {
        return Some(Line::Saved);
    }
    // Ссылка может быть обёрнута служебными знаками терминала.
    let start = line.find("https://")?;
    let url = line[start..]
        .split(|sign: char| sign.is_whitespace() || sign.is_control())
        .next()?;
    Some(Line::Url(url.to_owned()))
}

fn explain(reason: &str) -> String {
    let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    if reason.is_empty() {
        format!("{FAILED}Claude Code закрылся без объяснения. Нажмите «Войти» ещё раз.")
    } else {
        format!(
            "{FAILED}Claude Code пишет: {}",
            reason.chars().take(600).collect::<String>()
        )
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn steps(script: &str) -> (Vec<Step>, Option<String>) {
        let mut command = paths::hidden_command("powershell");
        command.args(["-NoProfile", "-Command", script]);
        let mut sign_in = SignIn::spawn(command).expect("start");
        let (mut steps, started) = (Vec::new(), Instant::now());
        while started.elapsed() < Duration::from_secs(30) {
            if let Some(step) = sign_in.poll() {
                let finished = matches!(step, Step::Finished(_));
                steps.push(step);
                if finished {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        (steps, sign_in.url.clone())
    }

    #[test]
    fn finished_sign_in_is_noticed_and_the_page_can_be_opened_again() {
        let (steps, url) =
            steps("'visit: https://claude.com/authorize?code=true'; 'Login successful.'");
        assert_eq!(steps, [Step::Saved, Step::Finished(Ok(()))]);
        assert_eq!(
            url.as_deref(),
            Some("https://claude.com/authorize?code=true")
        );
    }

    #[test]
    fn failed_sign_in_keeps_the_reason() {
        let (steps, _) = steps("[Console]::Error.WriteLine('not saved'); exit 1");
        let [Step::Finished(Err(reason))] = &steps[..] else {
            panic!("{steps:?}")
        };
        assert!(reason.contains("not saved"), "{reason}");
    }
}

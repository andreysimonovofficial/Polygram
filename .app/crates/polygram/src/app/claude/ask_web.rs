//! Один вопрос к Claude с поиском в интернете: без карты, файлов и сессии.

use std::io::{Read, Write};
use std::process::Stdio;
use std::time::{Duration, Instant};

use super::{connect::own_account, run::program};
use crate::app::paths;

const LIMIT: Duration = Duration::from_secs(170);
const SILENT: &str = "Claude не ответил. Проверьте интернет и попробуйте ещё раз.";

pub(crate) fn installed() -> bool {
    program().is_ok()
}

/// Ждёт ответ. Когда `wanted` говорит «нет», работа прекращается.
pub(crate) fn ask_web(
    prompt: &str,
    key: Option<&str>,
    wanted: impl Fn() -> bool,
) -> Result<String, String> {
    let mut command = paths::hidden_command(&program()?.to_string_lossy());
    command
        .args([
            "-p",
            "--model",
            "sonnet",
            "--strict-mcp-config",
            "--tools",
            "WebSearch,WebFetch",
            "--allowedTools",
            "WebSearch,WebFetch",
        ])
        .args([
            "--no-session-persistence",
            "--system-prompt",
            "Выполни задание из сообщения. Ответ читает программа, поэтому он идёт без вступлений.",
        ])
        .current_dir(super::default_folder()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    own_account(&mut command, key);
    let mut child = command.spawn().map_err(|_| SILENT.to_owned())?;
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(prompt.as_bytes());
    }
    let output = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut answer = String::new();
        output.map(|mut output| output.read_to_string(&mut answer));
        answer
    });
    let started = Instant::now();
    while child.try_wait().ok().flatten().is_none() {
        if started.elapsed() > LIMIT || !wanted() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(SILENT.to_owned());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let answer = reader.join().unwrap_or_default();
    if answer.trim().is_empty() {
        Err(SILENT.to_owned())
    } else {
        Ok(answer)
    }
}

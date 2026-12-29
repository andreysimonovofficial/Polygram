//! Подключения Claude Code: почта, календарь и другие сервисы. Агент видит только те, что выбрали для его узла.

use std::process::Stdio;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use egui::Ui;
use serde::{Deserialize, Serialize};

use super::{connect::own_account, link::Remote, run::program, ClaudeLink};
use crate::app::{design, paths, voice, PolygramApp};

/// Подключение из списка Claude Code.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct Connection {
    /// Имя, под которым его знает Claude Code.
    pub(super) name: String,
    /// Готово к работе; иначе в него нужно войти.
    pub(super) ready: bool,
}

/// Chrome человека с расширением Claude. Claude Code подключает его сам, в списке `mcp list` его нет.
const CHROME: &str = "claude-in-chrome";

type Listed = Result<Vec<Connection>, String>;

#[derive(Default)]
pub(super) struct Connections {
    /// Место, для которого получен список: сервер или этот компьютер.
    place: String,
    list: Option<Listed>,
    waiting: Option<Receiver<Listed>>,
}

impl Connections {
    /// Список, если он уже известен. Проверка идёт в фоне и бывает долгой.
    pub(super) fn known(&mut self) -> Option<&Listed> {
        if let Some(waiting) = &self.waiting {
            match waiting.try_recv() {
                Ok(list) => (self.list, self.waiting) = (Some(list), None),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.waiting = None,
            }
        }
        self.list.as_ref()
    }

    pub(super) fn loading(&self) -> bool {
        self.waiting.is_some()
    }

    pub(super) fn refresh(&mut self, ask: impl FnOnce() -> Listed + Send + 'static) {
        if self.waiting.is_some() {
            return;
        }
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(ask());
        });
        (self.list, self.waiting) = (None, Some(receiver));
    }
}

/// Спрашивает сам Claude Code: другого источника у этого списка нет.
pub(super) fn ask_here() -> Listed {
    let mut command = paths::hidden_command(&program()?.to_string_lossy());
    command.args(["mcp", "list"]).current_dir(super::default_folder()?).stdin(Stdio::null());
    own_account(&mut command, voice::key_store::load_claude_key().as_deref());
    let output = command.output().map_err(|error| format!("Claude Code не ответил: {error}"))?;
    if !output.status.success() {
        return Err("Claude Code не назвал свои подключения.".to_owned());
    }
    Ok(parse(&String::from_utf8_lossy(&output.stdout)))
}

/// Подключение ведёт к карте Polygram. Свою карту агент получает и так, а такое подключение открыло бы чужую.
fn leads_to_a_map(text: &str) -> bool {
    text.to_lowercase().contains("polygram")
}

/// Подключения, которые агент действительно получит.
pub(super) fn given(chosen: &[String]) -> Vec<String> {
    chosen.iter().filter(|name| !leads_to_a_map(name)).map(|name| key(name)).collect()
}

/// Агенту дали браузер.
pub(super) fn with_chrome(chosen: &[String]) -> bool {
    chosen.iter().any(|name| name == CHROME)
}

/// Кроме браузера, выбран хотя бы один сервис.
pub(super) fn with_services(chosen: &[String]) -> bool {
    given(chosen).iter().any(|name| name != CHROME)
}

/// Строка списка: «имя: адрес - состояние».
fn parse(text: &str) -> Vec<Connection> {
    text.lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once(": ")?;
            let known = [" - ✔", " - ✘", " - !", " - ⏸", " - ✓", " - ✗", " - ⚠"].iter().any(|mark| rest.contains(mark));
            (known && !leads_to_a_map(line)).then(|| Connection { name: name.trim().to_owned(), ready: rest.contains(" - ✔") || rest.contains(" - ✓") })
        })
        .collect()
}

/// Так Claude Code пишет имя подключения внутри имени инструмента.
pub(super) fn key(name: &str) -> String {
    name.chars().map(|sign| if sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_') { sign } else { '_' }).collect()
}

fn title(name: &str) -> &str {
    if name == CHROME {
        return "Браузер Chrome";
    }
    name.strip_prefix("claude.ai ").unwrap_or(name)
}

pub(super) fn render(ui: &mut Ui, app: &mut PolygramApp, link: &mut ClaudeLink) {
    let theme = app.canvas.theme;
    let server = app.claude.links.work_server();
    let place = server.as_ref().map(|server| server.id.clone()).unwrap_or_default();
    let connections = &mut app.claude.connections;
    if connections.place != place {
        *connections = Connections { place, ..Connections::default() };
    }
    design::muted(ui, &theme, "Подключения");
    let known = connections.known().cloned();
    let mut shown: Vec<Connection> = link.connections.iter().filter(|name| *name != CHROME).map(|name| Connection { name: name.clone(), ready: true }).collect();
    if let Some(Ok(list)) = &known {
        shown.retain(|chosen| !list.iter().any(|other| other.name == chosen.name));
        shown.extend(list.iter().cloned());
    }
    shown.insert(0, Connection { name: CHROME.to_owned(), ready: true });
    for connection in &shown {
        let mut on = link.connections.contains(&connection.name);
        let title = title(&connection.name);
        let label = if connection.ready { title.to_owned() } else { format!("{title}: нужен вход в Claude") };
        if crate::app::controls::checkbox(ui, &mut on, label).changed() {
            link.connections.retain(|name| *name != connection.name);
            if on {
                link.connections.push(connection.name.clone());
            }
        }
    }
    if with_chrome(&link.connections) {
        design::muted(
            ui,
            &theme,
            "Агент открывает и читает страницы в Вашем Chrome, под Вашими входами. Каждое нажатие и ввод ждут «Разрешить». \
             Нужны открытый Chrome и расширение Claude на компьютере, где работает агент.",
        );
    }
    let about = match &known {
        Some(Err(error)) => error.as_str(),
        Some(Ok(list)) if list.is_empty() => "В Claude ещё ничего не подключено.",
        _ if app.claude.connections.loading() => "Спрашиваем Claude Code, это занимает до минуты…",
        _ => "Почта, календарь и другие сервисы Вашего Claude. Агент видит только отмеченные.",
    };
    design::muted(ui, &theme, about);
    if app.claude.connections.loading() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    } else if crate::app::controls::plain(ui, if known.is_some() { "Обновить список" } else { "Выбрать подключения" }).clicked() {
        match (&server, app.claude.links.remote()) {
            (None, _) => app.claude.connections.refresh(ask_here),
            (Some(_), Some(remote)) => app.claude.connections.refresh(move || ask_server(&remote)),
            (Some(_), None) => app.claude.connections.list = Some(Err("Сервер не в сети. Повторите, когда он появится.".to_owned())),
        }
    }
}

fn ask_server(remote: &Remote) -> Listed {
    for _ in 0..45 {
        if let Some(list) = remote.connections()? {
            return Ok(list);
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    Err("Сервер не успел ответить. Повторите.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_claude_code_is_understood() {
        let text = "Checking MCP server health…\n\nclaude.ai Buffer: https://mcp.buffer.com/mcp - ✔ Connected\n\
                    claude.ai Figma: https://mcp.figma.com/mcp - ! Needs authentication\n\
                    claude.ai Polygram MCP (2): https://a/mcp - ✘ Failed to connect — HTTP 502: Error\n";
        let list = parse(text);
        let ready: Vec<_> = list.iter().map(|connection| (connection.name.as_str(), connection.ready)).collect();
        assert_eq!(ready, [("claude.ai Buffer", true), ("claude.ai Figma", false)], "чужую карту выбрать нельзя");
        assert_eq!(given(&["claude.ai Polygram MCP".to_owned(), "claude.ai Buffer".to_owned()]), ["claude_ai_Buffer"]);
        let chrome = [CHROME.to_owned()];
        assert!(with_chrome(&chrome) && !with_services(&chrome) && with_services(&["claude.ai Buffer".to_owned()]));
        assert_eq!((key("claude.ai Buffer"), title("claude.ai Buffer")), ("claude_ai_Buffer".to_owned(), "Buffer"));
    }
}

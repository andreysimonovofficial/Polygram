//! Плагины и навыки Claude Code: почта, календарь, документы. Агент получает только то, что выдали его узлу.
//!
//! Решение описано в `docs/DECISIONS/ADR-037-agent-tools.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use super::{connect::own_account, link::Remote, run::program};
use crate::app::{paths, persistence, voice, PolygramApp};

#[path = "../../../../mcp/src/service_action.rs"]
mod service_action;
pub(super) use service_action::reads;

/// Плагин из списка Claude Code вместе с его инструментами.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Connection {
    /// Имя, под которым его знает Claude Code.
    pub(crate) name: String,
    /// Готово к работе; иначе в него нужно войти.
    pub(crate) ready: bool,
    /// Сервис не ответил: вход в него есть, а инструменты известны с прошлого раза.
    pub(crate) asleep: bool,
    pub(crate) tools: Vec<String>,
}

/// Навык Claude: папка с инструкцией, которую агент открывает, когда задача подходит.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Skill {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) about: String,
}

/// Всё, что Claude Code может дать агентам в одном месте.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Inventory {
    pub(crate) list: Vec<Connection>,
    pub(crate) skills: Vec<Skill>,
}

/// Chrome человека с расширением Claude. Claude Code подключает его сам, среди своих сервисов не называет.
pub(crate) const CHROME: &str = "claude-in-chrome";
/// Так имя инструмента отделено от имени плагина. Прежние версии такую запись не узнают и ничего не откроют.
const PART: &str = "__";
/// Навыки приложений Claude: в Polygram они ничего не дают.
const USELESS: [&str; 9] = [
    "android-widget-builder",
    "iphone-widget-builder",
    "built-in-browser",
    "chrome-browser",
    "computer-use",
    "docs",
    "setup-claude",
    "consolidate-memory",
    "explain-usage",
];
/// Список спрашивается заново, если он старше.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// Медленный сервис список не задерживает.
const PATIENCE: Duration = Duration::from_secs(20);
/// Раньше этого список ещё может пополниться.
const SETTLE: Duration = Duration::from_secs(4);
/// Столько ждём сам Claude Code.
const LIMIT: Duration = Duration::from_secs(60);
const FILE: &str = "polygram.tools.json";

type Listed = Result<Inventory, String>;

/// Списки плагинов и навыков. Показывается последний известный, свежий приходит в фоне.
#[derive(Default)]
pub(super) struct Connections {
    /// Известные списки: сервер или этот компьютер, у него имя пустое.
    known: BTreeMap<String, Inventory>,
    loaded: bool,
    error: Option<String>,
    asked: Option<(String, Instant)>,
    waiting: Option<Receiver<Listed>>,
}

impl Connections {
    /// Забирает готовый ответ. `true` — список изменился, его нужно сохранить.
    fn take(&mut self) -> bool {
        let Some(waiting) = &self.waiting else {
            return false;
        };
        let answer = match waiting.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("Claude Code не ответил.".to_owned()),
        };
        self.waiting = None;
        let place = self
            .asked
            .as_ref()
            .map(|(place, _)| place.clone())
            .unwrap_or_default();
        match answer {
            Ok(mut fresh) => {
                self.error = None;
                let old = self.known.entry(place).or_default();
                keep_known(old, &mut fresh);
                let changed = *old != fresh;
                *old = fresh;
                changed
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    fn refresh(&mut self, place: &str, ask: impl FnOnce() -> Listed + Send + 'static) {
        if self.waiting.is_some() {
            return;
        }
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(ask());
        });
        (self.asked, self.waiting) = (Some((place.to_owned(), Instant::now())), Some(receiver));
    }

    /// Ответ другому компьютеру: `None` — Claude Code ещё спрашивают.
    pub(super) fn for_device(&mut self) -> Option<Listed> {
        self.take();
        if self.waiting.is_none() && self.asked.is_none() {
            self.refresh("", ask_here);
            return None;
        }
        if self.waiting.is_some() {
            return None;
        }
        // Следующий вопрос получит свежий список.
        self.asked = None;
        Some(
            self.error
                .take()
                .map_or_else(|| Ok(self.known.get("").cloned().unwrap_or_default()), Err),
        )
    }

    #[cfg(test)]
    pub(super) fn known_for_tests(&mut self, inventory: Inventory) {
        (self.loaded, self.asked) = (true, Some((String::new(), Instant::now())));
        self.known.insert(String::new(), inventory);
    }
}

/// Сервис, который сейчас молчит, не теряет ни строки, ни инструментов: список не прыгает.
fn keep_known(old: &Inventory, fresh: &mut Inventory) {
    for service in fresh
        .list
        .iter_mut()
        .filter(|service| service.tools.is_empty())
    {
        if let Some(before) = old.list.iter().find(|before| before.name == service.name) {
            service.tools.clone_from(&before.tools);
        }
    }
}

/// Спрашивает сам Claude Code: запускает его без задачи и без расходов и читает плагины, инструменты и навыки.
pub(super) fn ask_here() -> Listed {
    let mut command = paths::hidden_command(&program()?.to_string_lossy());
    command
        .args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-prompts",
            "none",
        ])
        .current_dir(super::default_folder()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    own_account(&mut command, voice::key_store::load_claude_key().as_deref());
    let mut child = command
        .spawn()
        .map_err(|error| format!("Claude Code не ответил: {error}"))?;
    let (input, output) = (child.stdin.take(), child.stdout.take());
    let answer = input
        .zip(output)
        .ok_or_else(|| "Claude Code не ответил.".to_owned())
        .and_then(|(input, output)| talk(input, output, SETTLE));
    let _ = child.kill();
    let _ = child.wait();
    answer
}

fn talk(
    mut input: impl Write,
    output: impl std::io::Read + Send + 'static,
    settle: Duration,
) -> Listed {
    const SILENT: &str = "Claude Code не назвал плагины. Проверьте вход: настройки, «Аккаунты».";
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
    });
    let mut ask = |id: &str, what: &str| {
        let question =
            json!({ "type": "control_request", "request_id": id, "request": { "subtype": what } });
        writeln!(input, "{question}")
            .and_then(|()| input.flush())
            .map_err(|_| SILENT.to_owned())
    };
    ask("skills", "initialize")?;
    ask("plugins", "mcp_status")?;
    let started = Instant::now();
    let mut skills = None;
    let mut list = None;
    let mut known: Option<Vec<Connection>> = None;
    while list.is_none() || skills.is_none() {
        let left = LIMIT.checked_sub(started.elapsed()).ok_or(SILENT)?;
        let line = lines.recv_timeout(left).map_err(|_| SILENT.to_owned())?;
        let Ok(message) = serde_json::from_str::<JsonValue>(&line) else {
            continue;
        };
        let answer = &message["response"];
        match answer["request_id"].as_str() {
            _ if message["type"] != "control_response" => {}
            Some(_) if answer["subtype"] == "error" => return Err(
                "Claude Code устарел и не называет плагины. Обновите его командой claude update."
                    .to_owned(),
            ),
            Some("skills") => skills = Some(parse_skills(&answer["response"])),
            Some("plugins") => {
                let (services, waiting) = parse_services(&answer["response"]);
                // Плагины аккаунта Claude Code узнаёт не сразу: первый ответ бывает пустым.
                let settled =
                    !waiting && started.elapsed() >= settle && known.as_ref() == Some(&services);
                if !settled && started.elapsed() < PATIENCE {
                    known = Some(services);
                    std::thread::sleep(Duration::from_millis(700));
                    ask("plugins", "mcp_status")?;
                } else {
                    list = Some(services);
                }
            }
            _ => {}
        }
    }
    Ok(Inventory {
        list: list.unwrap_or_default(),
        skills: skills.unwrap_or_default(),
    })
}

/// Плагины из ответа `mcp_status` и признак, что кто-то из них ещё подключается.
fn parse_services(answer: &JsonValue) -> (Vec<Connection>, bool) {
    let services = answer["mcpServers"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let waiting = services
        .iter()
        .any(|service| service["status"] == "pending");
    let list = services.iter().filter_map(|service| {
        let name = service["name"]
            .as_str()
            .filter(|name| !leads_to_a_map(name) && *name != CHROME)?;
        let tools = service["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|tool| tool["name"].as_str());
        let status = service["status"].as_str().unwrap_or_default();
        (status != "disabled").then(|| Connection {
            name: name.to_owned(),
            ready: status != "needs-auth",
            asleep: matches!(status, "failed" | "pending"),
            tools: tools.map(str::to_owned).collect(),
        })
    });
    (list.collect(), waiting)
}

/// Навыки из ответа `initialize`: встроенные команды Claude Code навыками не считаются.
fn parse_skills(answer: &JsonValue) -> Vec<Skill> {
    let commands = answer["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|command| command["builtin"] != true);
    let mut skills: Vec<Skill> = commands
        .filter_map(|command| {
            let name = command["name"]
                .as_str()
                .filter(|name| !USELESS.contains(name))?;
            let about: String = command["description"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(400)
                .collect();
            Some(Skill {
                name: name.to_owned(),
                about,
            })
        })
        .collect();
    skills.sort_by(|one, other| one.name.cmp(&other.name));
    skills.dedup_by(|one, other| one.name == other.name);
    skills
}

/// Подключение ведёт к карте Polygram. Свою карту агент получает и так, а такое подключение открыло бы чужую.
fn leads_to_a_map(text: &str) -> bool {
    text.to_lowercase().contains("polygram")
}

/// Подключения, которые агент действительно получит.
pub(super) fn given(chosen: &[String]) -> Vec<String> {
    chosen
        .iter()
        .filter(|name| !leads_to_a_map(name))
        .map(|name| key(name))
        .collect()
}

/// Агенту дали браузер.
pub(super) fn with_chrome(chosen: &[String]) -> bool {
    chosen.iter().any(|name| name == CHROME)
}

/// Кроме браузера, выбран хотя бы один сервис.
pub(super) fn with_services(chosen: &[String]) -> bool {
    given(chosen).iter().any(|name| name != CHROME)
}

/// Так Claude Code пишет имя подключения внутри имени инструмента.
pub(super) fn key(name: &str) -> String {
    name.chars()
        .map(|sign| {
            if sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_') {
                sign
            } else {
                '_'
            }
        })
        .collect()
}

pub(crate) fn title(name: &str) -> &str {
    if name == CHROME {
        return "Браузер Chrome";
    }
    name.strip_prefix("claude.ai ").unwrap_or(name)
}

/// Что из плагина выдано узлу.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Given {
    Nothing,
    All,
    Some(BTreeSet<String>),
}

impl Given {
    pub(crate) fn has(&self, tool: &str) -> bool {
        match self {
            Self::Nothing => false,
            Self::All => true,
            Self::Some(tools) => tools.contains(tool),
        }
    }
}

pub(crate) fn given_of(chosen: &[String], plugin: &str) -> Given {
    if chosen.iter().any(|name| name == plugin) {
        return Given::All;
    }
    let part = |name: &String| {
        name.strip_prefix(plugin)?
            .strip_prefix(PART)
            .map(str::to_owned)
    };
    let tools: BTreeSet<String> = chosen.iter().filter_map(part).collect();
    if tools.is_empty() {
        Given::Nothing
    } else {
        Given::Some(tools)
    }
}

/// Меняет набор одного плагина, остальные не трогает.
pub(crate) fn give(chosen: &mut Vec<String>, plugin: &str, given: Given) {
    let part = format!("{plugin}{PART}");
    chosen.retain(|name| name != plugin && !name.starts_with(&part));
    match given {
        Given::Nothing => {}
        Given::All => chosen.push(plugin.to_owned()),
        Given::Some(tools) => chosen.extend(tools.iter().map(|tool| format!("{part}{tool}"))),
    }
    chosen.sort();
}

/// Выданные плагины словами: «Buffer, Gmail (3)».
pub(crate) fn words(chosen: &[String]) -> String {
    let plugin = |name: String| match given_of(chosen, &name) {
        Given::Some(tools) => format!("{} ({})", title(&name), tools.len()),
        _ => title(&name).to_owned(),
    };
    plugins_of(chosen)
        .into_iter()
        .map(plugin)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Плагины, из которых узлу что-то выдано.
pub(crate) fn plugins_of(chosen: &[String]) -> BTreeSet<String> {
    chosen
        .iter()
        .map(|name| {
            name.split_once(PART)
                .map_or(name.as_str(), |(plugin, _)| plugin)
                .to_owned()
        })
        .collect()
}

fn ask_server(remote: &Remote) -> Listed {
    for _ in 0..45 {
        if let Some(list) = remote.connections()? {
            return Ok(list);
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    Err("Сервер не успел ответить. Повторите.".to_owned())
}

impl PolygramApp {
    /// Список того места, где работают агенты. Известный виден сразу, свежий приходит в фоне.
    pub(crate) fn inventory(&mut self, now: bool) -> Option<&Inventory> {
        let file = persistence::beside(self, FILE);
        let place = self
            .claude
            .links
            .work_server()
            .map(|server| server.id)
            .unwrap_or_default();
        let remote = self.claude.links.remote();
        let connections = &mut self.claude.connections;
        if !std::mem::replace(&mut connections.loaded, true) {
            connections.known = std::fs::read(&file)
                .ok()
                .and_then(|text| serde_json::from_slice(&text).ok())
                .unwrap_or_default();
        }
        if connections.take() {
            if let Ok(text) = serde_json::to_vec(&connections.known) {
                let _ = std::fs::write(&file, text);
            }
        }
        let fresh = connections
            .asked
            .as_ref()
            .is_some_and(|(asked, at)| *asked == place && at.elapsed() < FRESH);
        if now || !fresh {
            match (place.is_empty(), remote) {
                (true, _) if cfg!(test) => {}
                (true, _) => connections.refresh("", ask_here),
                (false, Some(remote)) => connections.refresh(&place, move || ask_server(&remote)),
                (false, None) => {
                    connections.error = Some(
                        "Сервер не в сети. Список прежний, обновится, когда сервер появится."
                            .to_owned(),
                    )
                }
            }
        }
        connections.known.get(&place)
    }

    /// Список спрашивается прямо сейчас, и что пошло не так в прошлый раз.
    pub(crate) fn inventory_state(&self) -> (bool, Option<&str>) {
        (
            self.claude.connections.waiting.is_some(),
            self.claude.connections.error.as_deref(),
        )
    }

    #[cfg(test)]
    pub(crate) fn inventory_for_tests(&mut self, inventory: Inventory) {
        self.claude.connections.known_for_tests(inventory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_tools_and_skills_are_understood() {
        let status = json!({ "mcpServers": [
            { "name": "claude.ai Buffer", "status": "connected", "tools": [{ "name": "list_posts" }, { "name": "create_post" }] },
            { "name": "claude.ai Figma", "status": "needs-auth" },
            { "name": "claude.ai Gmail", "status": "pending" },
            { "name": "claude.ai Polygram MCP (2)", "status": "connected", "tools": [] },
        ] });
        let commands = json!({ "commands": [
            { "name": "clear", "builtin": true }, { "name": "docx", "description": "Word" }, { "name": "computer-use" },
        ] });
        let (list, waiting) = parse_services(&status);
        let short: Vec<_> = list
            .iter()
            .map(|service| {
                (
                    service.name.as_str(),
                    service.ready,
                    service.asleep,
                    service.tools.len(),
                )
            })
            .collect();
        assert_eq!(
            short,
            [
                ("claude.ai Buffer", true, false, 2),
                ("claude.ai Figma", false, false, 0),
                ("claude.ai Gmail", true, true, 0)
            ]
        );
        assert!(
            waiting,
            "чужую карту выбрать нельзя, а медленный сервис ещё ждут"
        );
        assert_eq!(
            parse_skills(&commands),
            [Skill {
                name: "docx".to_owned(),
                about: "Word".to_owned()
            }]
        );

        let old = Inventory {
            list: vec![Connection {
                name: "claude.ai Gmail".to_owned(),
                tools: vec!["read".to_owned()],
                ..Connection::default()
            }],
            skills: Vec::new(),
        };
        let mut fresh = Inventory {
            list,
            skills: Vec::new(),
        };
        keep_known(&old, &mut fresh);
        assert_eq!(
            fresh.list[2].tools,
            ["read"],
            "молчащий сервис помнит свои инструменты"
        );
    }

    #[test]
    fn claude_code_is_asked_until_every_service_answers() {
        let answers = [
            r#"{"type":"system","subtype":"init"}"#,
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"skills","response":{"commands":[]}}}"#,
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"plugins","response":{"mcpServers":[{"name":"a","status":"pending"}]}}}"#,
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"plugins","response":{"mcpServers":[{"name":"a","status":"connected","tools":[{"name":"get"}]}]}}}"#,
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"plugins","response":{"mcpServers":[{"name":"a","status":"connected","tools":[{"name":"get"}]}]}}}"#,
        ];
        let mut asked = Vec::new();
        let list = talk(
            &mut asked,
            std::io::Cursor::new(answers.join("\n")),
            Duration::ZERO,
        )
        .unwrap()
        .list;
        assert_eq!((list[0].asleep, list[0].tools.len()), (false, 1));
        assert_eq!(
            String::from_utf8(asked)
                .unwrap()
                .matches("mcp_status")
                .count(),
            3
        );
        assert!(talk(Vec::new(), std::io::empty(), Duration::ZERO).is_err());
    }

    #[test]
    fn a_plugin_is_given_whole_or_in_parts() {
        let mut chosen = vec!["claude.ai Gmail".to_owned()];
        let parts = Given::Some(BTreeSet::from(["list_posts".to_owned()]));
        give(&mut chosen, "claude.ai Buffer", parts.clone());
        assert_eq!(given_of(&chosen, "claude.ai Buffer"), parts);
        assert_eq!(
            given(&chosen),
            ["claude_ai_Buffer__list_posts", "claude_ai_Gmail"]
        );
        assert_eq!(plugins_of(&chosen).len(), 2);
        give(&mut chosen, "claude.ai Buffer", Given::All);
        assert_eq!(given_of(&chosen, "claude.ai Buffer"), Given::All);
        give(&mut chosen, "claude.ai Buffer", Given::Nothing);
        assert_eq!(chosen, ["claude.ai Gmail"]);
        assert_eq!(
            given(&["claude.ai Polygram MCP".to_owned()]),
            Vec::<String>::new()
        );
        let chrome = [CHROME.to_owned()];
        assert!(
            with_chrome(&chrome)
                && !with_services(&chrome)
                && with_services(&["claude.ai Buffer__get".to_owned()])
        );
        assert_eq!(
            (key("claude.ai Buffer"), title("claude.ai Buffer")),
            ("claude_ai_Buffer".to_owned(), "Buffer")
        );
    }
}

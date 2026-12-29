//! Чат Отдела или Процесса, на который отвечает Claude Code на этом компьютере.
//!
//! Решение описано в `docs/DECISIONS/ADR-013-claude-code-chats.md`.

mod approval;
mod connect;
mod connections;
mod link;
mod news;
mod run;
mod settings;
mod tool_names;
mod tools;

use std::collections::VecDeque;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::sidebar::model::{SidebarTarget, AGENT_ROOT_ID};
use super::sidebar::sessions::SessionStatus;
use super::sidebar::state::{MessageRole, ChatAction, ChatActionKind, ChatWidget, SidebarMessage};
use super::usage::Usage;
use super::{persistence, PolygramApp};
use approval::Decision;
pub(crate) use run::PlanLimit;
use run::{Event, Run};
mod ask_web;
pub use approval::Approval;
pub(crate) use ask_web::{ask_web, installed};
pub(crate) use approval::{render_autopilot, ASKED};
pub(crate) use connect::{render as render_executor, render_key};
pub(crate) use link::{render_confirmation as render_device_link, render_account, render_devices, render_drive, render_internet_backups};
pub(crate) use connections::words as plugin_words;
pub(crate) use settings::render as render_settings;
pub(crate) use tools::{show as show_tools, ToolsView, Toolset};

/// Каждый Claude Code — отдельная программа, поэтому одновременно работают немногие.
const MAX_RUNS: usize = 3;
const MAX_FILES: usize = 60;

/// Что Claude Code разрешено делать по сообщению пользователя.
/// Порядок важен: каждый следующий доступ шире предыдущего.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeAccess {
    #[default]
    Read,
    Edit,
    Auto,
}

impl ClaudeAccess {
    const ALL: [Self; 3] = [Self::Read, Self::Edit, Self::Auto];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Read => "Только читать",
            Self::Edit => "Читать и править файлы в папке",
            Self::Auto => "Править файлы и выполнять команды",
        }
    }

    /// Этот же доступ для проверки важных шагов.
    fn code(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Edit => "edit",
            Self::Auto => "auto",
        }
    }

    fn mode(self) -> &'static str {
        match self {
            Self::Read => "dontAsk",
            Self::Edit => "acceptEdits",
            Self::Auto => "auto",
        }
    }
}

/// Связь одного чата с Claude Code.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct ClaudeLink {
    pub enabled: bool,
    pub folder: String,
    /// Папка на сервере: она живёт отдельно от папки этого компьютера.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub server_folder: String,
    pub access: ClaudeAccess,
    /// Полный доступ без вопросов. Включает его только человек, на детей он не переходит.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub autopilot: bool,
    /// Шаги, которые человек разрешил этому узлу навсегда.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
    /// Плагины Claude, выданные этому узлу: целиком или «плагин__инструмент». Остальными агент не пользуется.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<String>,
    /// Навыки Claude, выключенные у этого узла: новый навык доступен сразу.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills_off: Vec<String>,
    /// Предел расходов узла и всех внутри него на день, в миллионных долях доллара.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_limit: Option<u64>,
}

impl ClaudeLink {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Собственная папка узла внутри обычной. После переименования узла находится прежняя: по номеру в конце имени.
fn own_folder(name: &str) -> Result<String, String> {
    let common = default_folder()?;
    let Some((_, id)) = name.rsplit_once('#').filter(|(_, id)| !id.is_empty() && id.chars().all(|sign| sign.is_alphanumeric() || "-_".contains(sign))) else {
        return Ok(common);
    };
    let ending = format!(" #{id}");
    let known = std::fs::read_dir(&common).ok().into_iter().flatten().flatten().find(|entry| {
        entry.file_name().to_str().is_some_and(|name| name.ends_with(&ending) || name == &ending[1..]) && entry.path().is_dir()
    });
    let folder = known.map_or_else(|| Path::new(&common).join(name), |entry| entry.path());
    // Имя пришло с другого компьютера: из обычной папки оно вывести не может.
    if folder.parent() != Some(Path::new(&common)) {
        return Ok(common);
    }
    std::fs::create_dir_all(&folder).map_err(|error| format!("Папка узла не создана: {error}"))?;
    Ok(folder.to_string_lossy().into_owned())
}

/// Обычная папка агентов: она есть всегда, выбирать её не нужно.
fn default_folder() -> Result<String, String> {
    let home = if cfg!(test) { Some(std::env::temp_dir().into_os_string()) } else { std::env::var_os("USERPROFILE") };
    let folder = Path::new(&home.ok_or("Windows не назвала папку пользователя.")?).join("Polygram").join("Проекты");
    std::fs::create_dir_all(&folder).map_err(|error| format!("Папка для агентов не создана: {error}"))?;
    Ok(folder.to_string_lossy().into_owned())
}

/// Как агент узнаёт, где он работает. Решается перед запуском: место могли сменить, пока задача ждала.
fn place_instruction(server: bool) -> &'static str {
    if server {
        "\n\nТы работаешь как Claude Code на сервере пользователя, твой ответ появится в чате Polygram на другом его \
         компьютере. Отвечай кратко. Готовые файлы и изображения называй полным путём в обратных \
         кавычках: Polygram заберёт их на тот компьютер и покажет в чате."
    } else {
        "\n\nТы работаешь как Claude Code на компьютере пользователя, твой ответ появится в чате Polygram. \
         Отвечай кратко. Готовые файлы и изображения называй полным путём в обратных кавычках: \
         Polygram покажет их в чате."
    }
}

/// Ответ Claude Code: сессия и сообщение в ней, от которого можно начать ветку.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct ClaudeStep {
    pub session: String,
    /// Сессия открывается только из своей папки.
    #[serde(default)]
    pub folder: String,
    pub message: String,
    /// Весь расход сессии Claude Code на этом шаге: следующий запуск назовёт его снова.
    #[serde(default)]
    pub total: Usage,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Request {
    request_id: String,
    target_id: String,
    /// Сессия чата: у каждой своя сессия Claude Code.
    pub(super) chat_session: String,
    /// Сообщение чата, на которое отвечает агент.
    #[serde(default)]
    event_id: String,
    prompt: String,
    system: String,
    folder: String,
    /// Сообщение написал человек: только из его слов агент дополняет Описание.
    #[serde(default)]
    from_user: bool,
    access: ClaudeAccess,
    #[serde(default)]
    autopilot: bool,
    #[serde(default)]
    allowed: Vec<String>,
    #[serde(default)]
    connections: Vec<String>,
    #[serde(default)]
    skills_off: Vec<String>,
    /// Файлы, которые агент записал во время этой работы.
    #[serde(default)]
    written: Vec<String>,
    /// Файлы этой сессии, которые агент вправе прочитать: их приложил человек или сделал другой агент.
    #[serde(default)]
    attached: Vec<String>,
    /// Реплика Совещания: её тоже ждёт человек.
    #[serde(default)]
    meeting: bool,
    /// Даются ли инструменты карты этого Polygram.
    map: bool,
    server: bool,
    /// Номер в автоматической цепочке передач: она не должна идти бесконечно.
    #[serde(default)]
    hop: u8,
    /// Работа уже начата: после перезапуска Polygram её не начинают с нуля.
    #[serde(default)]
    started: bool,
    /// Прерванная работа, которую Polygram продолжает сам. Второй обрыв — уже ошибка.
    #[serde(default)]
    again: bool,
    /// Ответ человека на важный шаг: Claude Code продолжит ровно с него.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decision: Option<Decision>,
    /// Сколько ещё можно потратить; решается перед самым запуском.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    budget: Option<u64>,
    /// Расход продолжаемой сессии до запуска; `None` — сессия новая.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<Usage>,
    /// Имя собственной папки узла в обычной папке агентов.
    #[serde(default)]
    own_folder: String,
    /// Отдел выполняет свой Процесс сам, без помощников.
    #[serde(default)]
    alone: bool,
}

/// Одно место из трёх всегда свободно для человека: работы, которые агенты начали сами,
/// занимают не больше двух.
fn has_place(running: usize, own_work: usize, from_user: bool) -> bool {
    running < MAX_RUNS && (from_user || own_work + 1 < MAX_RUNS)
}

impl Request {
    pub(crate) fn in_session(&self, target_id: &str, chat_session: &str) -> bool {
        self.target_id == target_id && self.chat_session == chat_session
    }

    /// Человек ждёт эту работу: он написал сообщение или нажал кнопку.
    fn by_person(&self) -> bool {
        self.from_user || self.meeting || self.decision.is_some()
    }

    /// Где живёт сессия: одинаковые пути на двух компьютерах — разные места.
    fn place(&self) -> String {
        if self.server {
            format!("сервер:{}", self.folder)
        } else {
            self.folder.clone()
        }
    }
}

/// Откуда начинается работа.
#[derive(Clone, Debug, PartialEq)]
enum Start {
    New,
    /// Сообщение в сессию идущего запуска.
    Continue(String),
    Branch(ClaudeStep),
}

#[derive(Default)]
pub struct ClaudeState {
    runs: Vec<Run>,
    queue: VecDeque<Request>,
    connect: connect::Connect,
    connections: connections::Connections,
    tool_names: tool_names::ToolNames,
    links: link::ClaudeLinks,
    /// Подписка подходит к пределу; после обновления предупреждение гаснет.
    plan_limit: Option<PlanLimit>,
    /// Узел, для которого человек включает автопилот.
    ask_autopilot: Option<String>,
    /// Сессия и шаг, который будет разрешён вместе с автопилотом.
    autopilot_step: Option<(String, String)>,
}

impl ClaudeState {
    /// Идёт работа агента. Задача, которая ждёт сервер, обновлению не мешает: она сохраняется.
    pub fn working(&self) -> bool {
        let ready = self.links.ready();
        !self.runs.is_empty() || self.queue.iter().any(|request| !request.server || ready) || self.links.working()
    }

    pub(crate) fn link_lost(&self) -> bool {
        self.links.lost()
    }

    pub(crate) fn plan_limit(&self) -> Option<PlanLimit> {
        self.plan_limit.filter(|limit| limit.resets > chrono::Local::now().timestamp())
    }

    /// Расход ещё не законченного ответа.
    pub(crate) fn live_usage(&self, target_id: &str, session: &str) -> Usage {
        self.runs.iter().find(|run| run.request.in_session(target_id, session)).map(|run| run.live).unwrap_or_default()
    }

    pub(crate) fn has_key(&self) -> bool {
        self.connect.has_key
    }

    pub fn refresh_login(&mut self) {
        self.connect.show();
    }

    /// Проверки не запускают настоящий Claude Code.
    #[cfg(test)]
    pub(crate) fn executor_for_tests(&mut self, ready: bool) {
        self.connect.login_for_tests(ready);
    }

    pub fn refresh_devices(&mut self) {
        self.links.show();
    }

    /// Введённый, но не сохранённый ключ или код не остаётся в закрытом окне.
    pub fn forget_typed_secrets(&mut self) {
        self.connect.key_input.clear();
    }

    /// Незаконченные работы. Они переживают перезапуск Polygram.
    pub fn unfinished(&self) -> Vec<Request> {
        self.runs.iter().map(|run| Request { started: true, ..run.request.clone() }).chain(self.queue.iter().cloned()).collect()
    }

    pub fn restore_unfinished(&mut self, requests: Vec<Request>) {
        self.queue = requests.into();
    }

    fn run_of(&self, target_id: &str, chat_session: &str) -> Option<&Run> {
        self.runs.iter().find(|run| run.request.in_session(target_id, chat_session))
    }

    /// Задача этой сессии ждёт, пока сервер сможет её принять.
    pub fn waits_for_server(&self, target_id: &str, chat_session: &str) -> bool {
        !self.links.ready()
            && self.run_of(target_id, chat_session).is_none()
            && self.queue.iter().any(|request| request.server && !request.started && request.in_session(target_id, chat_session))
    }

    /// Часть ответа, которую Claude Code уже написал в этой сессии.
    pub fn partial_answer(&self, target_id: &str, chat_session: &str) -> Option<&str> {
        self.run_of(target_id, chat_session)
            .map(|run| run.partial.trim())
            .filter(|text| !text.is_empty())
    }

    /// Строка о текущей работе; `None`, если сессия ничего не ждёт.
    pub fn activity(&self, target_id: &str, chat_session: &str) -> Option<String> {
        if self.waits_for_server(target_id, chat_session) {
            return Some(self.links.why_waiting().to_owned());
        }
        let running = self.run_of(target_id, chat_session).map(|run| format!("Агент {}…", run.activity));
        running.or_else(|| {
            let request = self.queue.iter().find(|request| request.in_session(target_id, chat_session))?;
            let text = if request.started { "ждёт связи с сервером, работа там продолжается…" } else { "ждёт очереди…" };
            Some(format!("Агент {text}"))
        })
    }
}

impl PolygramApp {
    /// Ставит поручение в очередь. Задача от Отдела или готового Запроса получает доступ, который
    /// выбрал человек, а работа, начатая внешним помощником, только читает.
    pub(crate) fn submit_claude(
        &mut self,
        target: &SidebarTarget,
        request_id: &str,
        chat_session: &str,
        event_id: &str,
        prompt: String,
        from_user: bool,
        hop: u8,
    ) -> Result<(), String> {
        // Ответы детей, пришедшие во время работы отдела, он разбирает за один ход.
        let waiting = self.claude.queue.iter_mut().find(|request| {
            !from_user && !request.from_user && !request.started && !request.again && request.in_session(&target.id, chat_session)
        });
        if let Some(waiting) = waiting {
            waiting.prompt.push_str(&format!("\n\n{prompt}"));
            let joined = waiting.request_id.clone();
            self.sidebar.close_cycle(&target.id, chat_session, request_id);
            self.sidebar.bind_cycle(&target.id, chat_session, &joined);
            return Ok(());
        }
        // Слова вместо кнопки «Разрешить» — отказ с пояснением.
        let decision = from_user.then(|| self.answer_with_words(&target.id, chat_session, &prompt)).flatten();
        let link = self.sidebar.node_config(&target.id).claude;
        // Помощник Поли только читает и думает: менять карту и файлы может она сама или агент узла.
        let outside = target.id == AGENT_ROOT_ID
            || !from_user && self.sidebar.session(&target.id, chat_session).is_some_and(|session| session.outside);
        let server = self.claude.links.work_server().is_some();
        let folder = if server { self.node_folder(&target.id, true) } else { self.session_folder(&target.id, chat_session)? };
        let request = Request {
            request_id: request_id.to_owned(),
            target_id: target.id.clone(),
            chat_session: chat_session.to_owned(),
            event_id: event_id.to_owned(),
            prompt,
            system: String::new(),
            folder,
            from_user,
            access: if outside { ClaudeAccess::Read } else { link.access },
            autopilot: link.autopilot && !outside,
            allowed: if outside { Vec::new() } else { link.allowed },
            // Помощник Поли тоже пользуется её плагинами, но только читает: за этим следит проверка шага.
            connections: if outside && target.id != AGENT_ROOT_ID { Vec::new() } else { link.connections },
            skills_off: link.skills_off,
            written: Vec::new(),
            attached: Vec::new(),
            meeting: self.sidebar.session(&target.id, chat_session).is_some_and(|session| session.of_meeting()),
            map: !server || self.claude.links.map_is_shared(),
            server,
            hop,
            budget: None,
            before: None,
            own_folder: self.own_folder(&target.id),
            started: false,
            again: false,
            decision,
            alone: self.sidebar.session(&target.id, chat_session).is_some_and(|session| session.own_work().is_some()),
        };
        // Ответ на вопрос агента раньше всего, что ждёт в этой сессии.
        if request.decision.is_some() {
            self.claude.queue.push_front(request);
        } else {
            self.claude.queue.push_back(request);
        }
        Ok(())
    }

    /// Своя папка узла, а без неё — папка ближайшего Отдела выше. Доступ так не передаётся.
    fn node_folder(&self, target_id: &str, server: bool) -> String {
        let objects = &self.canvas.objects;
        let parent = |id: &String| objects.iter().find(|object| object.id == *id)?.parent.clone();
        std::iter::successors(Some(target_id.to_owned()), parent)
            .take(objects.len() + 1)
            .map(|id| {
                let link = self.sidebar.node_config(&id).claude;
                if server { link.server_folder } else { link.folder }
            })
            .find(|folder| !folder.is_empty())
            .unwrap_or_default()
    }

    /// Название рядом с номером понятно человеку, а номер не меняется при переименовании узла.
    fn own_folder(&self, target_id: &str) -> String {
        let name: String = self.person_name(target_id).unwrap_or_default().chars().take(60).collect();
        let name = name.replace(|sign: char| sign.is_control() || "<>:\"/\\|?*#".contains(sign), " ");
        format!("{} #{target_id}", name.trim()).trim().to_owned()
    }

    /// Сессия открывается только из своей папки: начатая в общей папке там и продолжается.
    fn session_folder(&self, target_id: &str, session_id: &str) -> Result<String, String> {
        let folder = self.folder_here(target_id)?;
        let common = default_folder()?;
        let began = self.sidebar.session(target_id, session_id).and_then(|session| session.claude.as_ref()).map(|step| step.folder.as_str());
        let own = Path::new(&folder).parent() == Some(Path::new(&common));
        Ok(if own && began == Some(&common) { common } else { folder })
    }

    pub(crate) fn folder_here(&self, target_id: &str) -> Result<String, String> {
        let own = self.node_folder(target_id, false);
        // Работу, начатую на самом сервере, ждёт та же папка, что и присланную с ноутбука.
        let folder = if own.is_empty() && self.claude.is_server() { self.node_folder(target_id, true) } else { own };
        match folder {
            folder if folder.is_empty() => own_folder(&self.own_folder(target_id)),
            folder if Path::new(&folder).is_dir() => Ok(folder),
            folder => Err(format!("Папки «{folder}» нет. Измените её в настройках этого чата.")),
        }
    }

    /// Человек решил не ждать сервер: ожидающие задачи этого чата или всех чатов выполнит этот компьютер.
    pub(crate) fn run_waiting_here(&mut self, target_id: Option<&str>) {
        let mut queue = std::mem::take(&mut self.claude.queue);
        let mut refused = Vec::new();
        // Начатая работа уже идёт на сервере: второй раз здесь её не выполняют.
        for request in queue.iter_mut().filter(|request| request.server && !request.started) {
            if target_id.is_some_and(|id| id != request.target_id) {
                continue;
            }
            match self.folder_here(&request.target_id) {
                Ok(folder) => (request.server, request.map, request.folder) = (false, true, folder),
                Err(error) => refused.push((request.clone(), error)),
            }
        }
        queue.retain(|request| !refused.iter().any(|(other, _)| other.request_id == request.request_id));
        self.claude.queue = queue;
        for (request, error) in refused {
            self.finish_claude(&request, Err(error), None);
        }
        persistence::save_now(self);
    }

    /// Останавливает работу открытой сессии.
    pub(crate) fn stop_claude(&mut self, target_id: &str) {
        let session = self.sidebar.shown_session(target_id).map(|session| session.id.clone()).unwrap_or_default();
        self.stop_claude_session(target_id, &session);
    }

    pub(crate) fn stop_claude_session(&mut self, target_id: &str, session: &str) {
        let queued: VecDeque<Request> = {
            let (stopped, kept) = std::mem::take(&mut self.claude.queue)
                .into_iter()
                .partition(|request| request.in_session(target_id, session));
            self.claude.queue = kept;
            stopped
        };
        let (stopped, kept): (Vec<Run>, Vec<Run>) = std::mem::take(&mut self.claude.runs)
            .into_iter()
            .partition(|run| run.request.in_session(target_id, session));
        self.claude.runs = kept;
        let requests: Vec<_> = stopped.iter().map(|run| run.request.clone()).chain(queued).collect();
        stopped.into_iter().for_each(Run::cancel);
        for request in requests {
            self.finish_claude(&request, Err("Работа остановлена.".to_owned()), None);
        }
    }

    pub(crate) fn tick_claude(&mut self) {
        if self.claude.runs.is_empty() && self.claude.queue.is_empty() {
            return;
        }
        // Узел могли удалить с карты во время работы.
        let alive = |id: &str| id == AGENT_ROOT_ID || self.canvas.objects.iter().any(|object| object.id == id);
        let (runs, gone): (Vec<Run>, Vec<Run>) =
            std::mem::take(&mut self.claude.runs).into_iter().partition(|run| alive(&run.request.target_id));
        self.claude.runs = runs;
        gone.into_iter().for_each(Run::cancel);
        self.claude.queue.retain(|request| alive(&request.target_id));

        let mut finished = Vec::new();
        let mut opened = Vec::new();
        let mut spent = Vec::new();
        for run in &mut self.claude.runs {
            while let Some(event) = run.poll() {
                if let Event::Limit(limit) = event {
                    self.claude.plan_limit = Some(limit);
                    continue;
                }
                if let Event::Session(session) = &event {
                    let step = ClaudeStep { session: session.clone(), folder: run.request.place(), message: String::new(), total: run.request.before.unwrap_or_default() };
                    opened.push((run.request.target_id.clone(), run.request.chat_session.clone(), step));
                }
                if let Event::Finished { result, session, asked } = event {
                    let step = (!session.is_empty()).then(|| ClaudeStep {
                        session,
                        folder: run.request.place(),
                        message: run.last_message.clone(),
                        total: run.total,
                    });
                    let used = Usage::of_run(run.total, run.request.before, run.own);
                    spent.push((run.request.target_id.clone(), run.request.chat_session.clone(), used, run.plan));
                    finished.push((run.request.clone(), result, step, asked));
                    break;
                }
            }
        }
        // Номер сессии сохраняется сразу: после обрыва работа продолжится в ней, а не с нуля.
        if !opened.is_empty() {
            for (target_id, session_id, step) in opened {
                self.sidebar.set_claude_step(&target_id, &session_id, step);
            }
            persistence::save_now(self);
        }
        for (node, session, usage, plan) in spent {
            self.spend(&node, usage, plan);
            self.sidebar.add_usage(&node, &session, usage, plan, false, 0);
        }
        for (mut request, result, step, asked) in finished {
            let index = self.claude.runs.iter().position(|run| run.request.request_id == request.request_id);
            let (resumed, seen) = index
                .map(|index| self.claude.runs.remove(index))
                .map(|mut run| (run.resumed.take(), std::mem::take(&mut run.seen_state)))
                .unwrap_or_default();
            let lost = result.as_ref().is_err_and(|error| error.contains(run::LOST));
            let known = || self.sidebar.session(&request.target_id, &request.chat_session)?.claude.clone();
            if let (true, Some(session)) = (lost, resumed.or_else(|| known().map(|step| step.session))) {
                self.sidebar.forget_claude_session(&request.target_id, &session);
                request.started = false;
                self.claude.queue.push_front(request);
                continue;
            }
            if result.as_ref().is_err_and(|error| error.contains(run::INTERRUPTED)) {
                self.continue_interrupted(request);
                continue;
            }
            if step.is_some() {
                self.sidebar.set_seen_state(&request.target_id, &request.chat_session, seen);
            }
            if let Some(asked) = asked {
                if let Some(step) = step {
                    self.sidebar.set_claude_step(&request.target_id, &request.chat_session, step);
                }
                self.ask_person(&request, &asked);
                continue;
            }
            self.finish_claude(&request, result, step);
            self.return_answer(&request.target_id, &request.chat_session);
        }

        let ready = self.claude.links.ready();
        while let Some(index) = self.next_request(ready) {
            let Some(mut asked) = self.claude.queue.remove(index) else {
                break;
            };
            if asked.started {
                if asked.server {
                    // Работа на сервере шла без нас, нужен только ответ.
                    match self.claude.links.remote() {
                        Some(remote) => self.claude.runs.push(Run::on_server(asked, None, remote)),
                        None => {
                            self.claude.queue.push_front(asked);
                            break;
                        }
                    }
                } else {
                    self.continue_interrupted(asked);
                }
                continue;
            }
            let budget = self.budget(&asked.target_id);
            if budget == Some(0) {
                self.finish_claude(&asked, Err(crate::app::spending::REACHED.to_owned()), None);
                self.return_answer(&asked.target_id, &asked.chat_session);
                continue;
            }
            asked.budget = budget;
            let (start, words) = self.claude_start(&asked);
            let mut request = asked.clone();
            let target = SidebarTarget::resolve(&self.canvas.objects, Some(&asked.target_id));
            let state = self.node_state(&target, Some(&asked.chat_session));
            let session = self.sidebar.session(&asked.target_id, &asked.chat_session);
            let before = session.filter(|_| matches!(start, Start::Continue(_))).map_or("", |session| session.seen_state.as_str());
            let (state, seen) = news::news(&state, before);
            if !matches!(start, Start::Continue(_)) || asked.again {
                // Остановленного шага в новой сессии нет: агент дойдёт до него и спросит снова.
                request.decision = None;
            }
            let first: Vec<_> = state.into_iter().chain(words).collect();
            if asked.again {
                request.prompt = format!(
                    "Polygram перезапустился, и работа прервалась. Сначала проверь, что уже сделано, и закончи только \
                     оставшееся. Сделанное и отправленное не повторяй. Задача была такой:\n{}",
                    asked.prompt
                );
            }
            if !first.is_empty() {
                request.prompt = format!("{}\n\nНОВОЕ СООБЩЕНИЕ:\n{}", first.join("\n\n"), request.prompt);
            }
            if request.decision.is_some() {
                // Продолжение с того же шага: новое сообщение отменило бы его.
                request.prompt.clear();
            }
            request.system = self.node_rules(&target).unwrap_or_else(|| crate::app::poly_helper::RULES.to_owned());
            request.attached = self.attached_files(&asked.target_id, &asked.chat_session);
            asked.before = match &start {
                Start::New => None,
                Start::Continue(_) => Some(session.and_then(|session| session.claude.as_ref()).map(|step| step.total).unwrap_or_default()),
                Start::Branch(step) => Some(step.total),
            };
            let resumed = match &start {
                Start::New => None,
                Start::Continue(session) => Some(session.clone()),
                Start::Branch(step) => Some(step.session.clone()),
            };
            request.system.push_str(place_instruction(request.server));
            let started = if request.server {
                self.claude
                    .links
                    .remote()
                    .map(|remote| Run::on_server(request.clone(), Some(start), remote))
                    .ok_or_else(|| "Сервер отключился. Отправьте сообщение ещё раз.".to_owned())
            } else {
                self.claude_key().and_then(|key| Run::start(request.clone(), &start, key.as_deref()))
            };
            match started {
                Ok(mut run) => {
                    asked.started = true;
                    (run.request, run.resumed, run.seen_state) = (asked, resumed, seen);
                    self.claude.runs.push(run);
                    // После перезапуска начатая работа не выполнится второй раз с нуля.
                    persistence::save_now(self);
                }
                Err(error) => self.finish_claude(&request, Err(error), None),
            }
        }
    }

    /// Что приложил человек, агент читает и вне своей папки. Названное агентом — только из общей папки
    /// агентов: иначе один агент открывал бы другому любой файл компьютера.
    fn attached_files(&self, target_id: &str, session_id: &str) -> Vec<String> {
        let common = default_folder().unwrap_or_default();
        let shared = |path: &str| !common.is_empty() && Path::new(path).starts_with(&common) && !path.contains("..");
        let messages = self.sidebar.chats.get(target_id).map_or(&[][..], Vec::as_slice);
        let mut files: Vec<String> = Vec::new();
        for message in messages.iter().filter(|message| message.session_id.as_deref() == Some(session_id)) {
            let person = message.role == MessageRole::User && message.source_id.is_none();
            for widget in &message.widgets {
                let paths = match widget {
                    ChatWidget::Image { path, .. } | ChatWidget::File { path, .. } => vec![path],
                    ChatWidget::Comparison { before_path, after_path, .. } => vec![before_path, after_path],
                    _ => Vec::new(),
                };
                files.extend(paths.into_iter().filter(|path| person || shared(path)).cloned());
            }
        }
        // Файлы из описаний. Работе внешнего помощника они не открываются.
        if let Some(session) = self.sidebar.session(target_id, session_id).filter(|session| !session.outside) {
            files.extend(self.described_files(target_id));
            files.extend(session.own_work().into_iter().flat_map(|work| self.described_files(&work.target_id)));
        }
        files.sort();
        files.dedup();
        files
    }

    /// Следующая работа: внутри сессии строго по порядку, а человек не ждёт работ,
    /// которые агенты начали сами.
    fn next_request(&self, ready: bool) -> Option<usize> {
        let runs = &self.claude.runs;
        let own_work = runs.iter().filter(|run| !run.request.by_person()).count();
        let queue = &self.claude.queue;
        queue.iter().enumerate().position(|(index, request)| {
            let same = |other: &Request| other.in_session(&request.target_id, &request.chat_session);
            if request.server && !ready || runs.iter().any(|run| same(&run.request)) || queue.iter().take(index).any(same) {
                return false;
            }
            // Пока человек не ответил на вопрос агента, остальное в этой сессии ждёт.
            let session = self.sidebar.session(&request.target_id, &request.chat_session);
            if session.is_some_and(|session| session.approval.is_some()) {
                return false;
            }
            let from_user = queue.iter().any(|other| same(other) && other.by_person());
            request.started || has_place(runs.len(), own_work, from_user) && !run::in_use(&self.claude_start(request).0)
        })
    }

    /// Прерванная работа продолжается один раз, в своей сессии.
    fn continue_interrupted(&mut self, mut request: Request) {
        if request.again {
            let error = "Работа прервалась второй раз. Проверьте, что уже сделано, и напишите, продолжать ли.";
            self.finish_claude(&request, Err(error.to_owned()), None);
            return;
        }
        (request.started, request.again) = (false, true);
        self.claude.queue.push_front(request);
    }

    /// Каждая сессия чата ведёт свою сессию Claude Code, веткой начинается только «Повторить
    /// в новой ветке». Вместе с началом даются слова, которых Claude Code не слышал. Решается перед самым запуском,
    /// когда предыдущее сообщение той же сессии уже получило ответ.
    fn claude_start(&self, request: &Request) -> (Start, Option<String>) {
        let here = |step: &&ClaudeStep| step.folder == request.place();
        let (target_id, session_id) = (&request.target_id, &request.chat_session);
        let Some(session) = self.sidebar.session(target_id, session_id) else {
            return (Start::New, None);
        };
        if let Some(step) = session.claude.as_ref().filter(here) {
            let heard = |message: &SidebarMessage| message.claude.as_ref().is_some_and(|step| here(&step));
            let words = self.missed_words(target_id, session_id, &request.event_id, heard);
            return (Start::Continue(step.session.clone()), words);
        }
        let words = self.missed_words(target_id, session_id, &request.event_id, |_| false);
        let with_words = |first: Option<String>| {
            let parts: Vec<_> = first.into_iter().chain(words.clone()).collect();
            (!parts.is_empty()).then(|| parts.join("\n\n"))
        };
        if let Some(event_id) = &session.branch {
            let messages = self.sidebar.chats.get(&request.target_id).map_or(&[][..], Vec::as_slice);
            let Some(index) = messages
                .iter()
                .position(|message| message.event_id.as_deref() == Some(event_id))
            else {
                return (Start::New, words);
            };
            let source = &messages[index];
            if let Some(step) = source.claude.as_ref().filter(here) {
                return (Start::Branch(step.clone()), words);
            }
            // У запроса, чужого ответа и ошибки своего шага нет: сообщение передаётся текстом,
            // а разговор до него — веткой от предыдущего шага той же сессии.
            let quoted = with_words(Some(format!("Сообщение, от которого начата ветка:\n{}", source.text)));
            let previous = messages[..index].iter().rev().find_map(|message| {
                let same = message.session_id == source.session_id;
                message.claude.as_ref().filter(here).filter(|_| same)
            });
            return match previous {
                Some(step) => (Start::Branch(step.clone()), quoted),
                None => (Start::New, quoted),
            };
        }
        (Start::New, words)
    }

    fn finish_claude(
        &mut self,
        request: &Request,
        result: Result<String, String>,
        step: Option<ClaudeStep>,
    ) {
        let target_id = &request.target_id;
        let session_id = request.chat_session.clone();
        if self.sidebar.session(target_id, &session_id).is_none() {
            return;
        }
        if let Some(step) = &step {
            self.sidebar
                .set_claude_step(target_id, &session_id, step.clone());
        }
        let (text, status) = match result {
            Ok(text) => (text, SessionStatus::Done),
            Err(error) => (error, SessionStatus::Error),
        };
        let widgets = if status == SessionStatus::Error && !request.server && text.contains(run::CONNECT) {
            vec![ChatWidget::Actions {
                actions: vec![ChatAction {
                    id: format!("connect-claude:{}", request.request_id),
                    label: "Подключить".to_owned(),
                    kind: ChatActionKind::ConnectClaude,
                }],
            }]
        } else if request.server {
            // Путь сервера здесь может вести к чужому файлу: показываются только пришедшие оттуда.
            file_widgets("", &request.written, Path::new(""))
        } else {
            file_widgets(&text, &request.written, Path::new(&request.folder))
        };
        let event_id = format!("{}:claude", request.request_id);
        self.sidebar
            .close_cycle(target_id, &session_id, &request.request_id);
        self.sidebar.complete_session(
            target_id,
            &session_id,
            text,
            event_id.clone(),
            widgets,
            status,
        );
        let message = self
            .sidebar
            .chats
            .get_mut(target_id)
            .and_then(|messages| {
                messages
                    .iter_mut()
                    .rev()
                    .find(|message| message.event_id.as_deref() == Some(&event_id))
            });
        if let Some(message) = message {
            // От ошибки ветку не начинают.
            message.claude =
                step.filter(|step| status == SessionStatus::Done && !step.message.is_empty());
        }
        persistence::save_now(self);
    }
}

/// Файлы, названные в ответе в обратных кавычках или записанные за эту работу, показываются прямо в чате.
/// Существующие файлы, которые агент записал или назвал в ответе.
fn named_files(text: &str, written: &[String], folder: &Path) -> Vec<std::path::PathBuf> {
    let mut found: Vec<std::path::PathBuf> = Vec::new();
    for name in text.split('`').skip(1).step_by(2).map(str::trim).chain(written.iter().map(String::as_str)) {
        // Пустые и многострочные вставки — не пути; сетевые пути не открываем.
        if name.is_empty() || name.contains('\n') || name.starts_with("\\\\") || name.starts_with("//") {
            continue;
        }
        // Один и тот же файл называют и с прямыми, и с обратными косыми чертами.
        let path: std::path::PathBuf = folder.join(name).components().collect();
        if found.len() < MAX_FILES && path.is_file() && !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

fn file_widgets(text: &str, written: &[String], folder: &Path) -> Vec<ChatWidget> {
    named_files(text, written, folder)
        .into_iter()
        .map(|path| {
            let title = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let extension = path
                .extension()
                .map(|extension| extension.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let path = path.to_string_lossy().into_owned();
            if matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp") {
                ChatWidget::Image {
                    alt: title.clone(),
                    title,
                    path,
                }
            } else {
                ChatWidget::File {
                    title,
                    path,
                    open_label: "Открыть".to_owned(),
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;

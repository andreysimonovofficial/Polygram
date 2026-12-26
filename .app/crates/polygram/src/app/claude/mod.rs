//! Чат Отдела или Процесса, на который отвечает Claude Code на этом компьютере.
//!
//! Решение описано в `docs/DECISIONS/ADR-013-claude-code-chats.md`.

mod connect;
mod link;
mod run;
mod settings;

use std::collections::VecDeque;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::sidebar::model::SidebarTarget;
use super::sidebar::sessions::SessionStatus;
use super::sidebar::state::{ChatAction, ChatActionKind, ChatWidget, SidebarMessage};
use super::{persistence, shared_map, PolygramApp};
use run::{Event, Run};
pub(crate) use connect::render as render_connect;
pub(crate) use link::{render_confirmation as render_device_link, render_devices, render_internet_backups};
pub(crate) use settings::render as render_settings;

/// Каждый Claude Code — отдельная программа, поэтому одновременно работают немногие.
const MAX_RUNS: usize = 3;
const MAX_FILES: usize = 6;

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

    fn title(self) -> &'static str {
        match self {
            Self::Read => "Только читать",
            Self::Edit => "Читать и править файлы в папке",
            Self::Auto => "Править файлы и выполнять команды",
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
    /// Отмеченный шаг из карт до 0.1.14. При открытии карты он становится образцом.
    #[serde(skip_serializing)]
    pub success: Option<ClaudeStep>,
}

impl ClaudeLink {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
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
         компьютере. Отвечай кратко. Файлы остаются на сервере: называй их полным путём."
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
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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
    /// Даются ли инструменты карты этого Polygram.
    map: bool,
    server: bool,
    /// Номер в автоматической цепочке передач: она не должна идти бесконечно.
    #[serde(default)]
    hop: u8,
}

impl Request {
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
    links: link::ClaudeLinks,
}

impl ClaudeState {
    /// Идёт работа агента. Задача, которая ждёт сервер, обновлению не мешает: она сохраняется.
    pub fn working(&self) -> bool {
        let ready = self.links.ready();
        !self.runs.is_empty() || self.queue.iter().any(|request| !request.server || ready) || self.links.working()
    }

    pub fn refresh_login(&mut self) {
        self.connect.show();
    }

    pub fn refresh_devices(&mut self) {
        self.links.show();
    }

    /// Введённый, но не сохранённый ключ или код не остаётся в закрытом окне.
    pub fn forget_typed_secrets(&mut self) {
        self.connect.key_input.clear();
    }

    /// Задачи, которые ждут сервер. Они переживают перезапуск Polygram.
    pub fn waiting_for_server(&self) -> Vec<Request> {
        self.queue.iter().filter(|request| request.server).cloned().collect()
    }

    pub fn restore_waiting(&mut self, requests: Vec<Request>) {
        self.queue = requests.into();
    }

    /// Задача этого чата ждёт, пока сервер сможет её принять.
    pub fn waits_for_server(&self, target_id: &str) -> bool {
        !self.links.ready()
            && !self.runs.iter().any(|run| run.request.target_id == target_id)
            && self.queue.iter().any(|request| request.server && request.target_id == target_id)
    }

    /// Часть ответа, которую Claude Code уже написал этому чату.
    pub fn partial_answer(&self, target_id: &str) -> Option<&str> {
        self.runs
            .iter()
            .find(|run| run.request.target_id == target_id)
            .map(|run| run.partial.trim())
            .filter(|text| !text.is_empty())
    }

    /// Строка о текущей работе; `None`, если чат ничего не ждёт.
    pub fn activity(&self, target_id: &str) -> Option<String> {
        if self.waits_for_server(target_id) {
            return Some(self.links.why_waiting().to_owned());
        }
        let running = self
            .runs
            .iter()
            .find(|run| run.request.target_id == target_id)
            .map(|run| format!("Claude Code: {}…", run.activity));
        running.or_else(|| {
            self.queue
                .iter()
                .any(|request| request.target_id == target_id)
                .then(|| "Claude Code: ждёт очереди…".to_owned())
        })
    }
}

impl PolygramApp {
    /// Ставит поручение в очередь. Полный выбранный доступ получает только сообщение
    /// пользователя из этого окна: чужой узел или внешний агент запускает лишь чтение.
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
        let link = self.sidebar.node_config(&target.id).claude;
        let server = self.claude.links.work_server().is_some();
        let folder = if server { link.server_folder } else { self.folder_here(&target.id)? };
        self.claude.queue.push_back(Request {
            request_id: request_id.to_owned(),
            target_id: target.id.clone(),
            chat_session: chat_session.to_owned(),
            event_id: event_id.to_owned(),
            prompt,
            system: String::new(),
            folder,
            from_user,
            access: if from_user { link.access } else { ClaudeAccess::Read },
            map: !server || self.claude.links.map_is_shared(),
            server,
            hop,
        });
        Ok(())
    }

    fn folder_here(&self, target_id: &str) -> Result<String, String> {
        match self.sidebar.node_config(target_id).claude.folder {
            folder if folder.is_empty() => default_folder(),
            folder if Path::new(&folder).is_dir() => Ok(folder),
            folder => Err(format!("Папки «{folder}» нет. Измените её в настройках этого чата.")),
        }
    }

    /// Человек решил не ждать сервер: ожидающие задачи этого чата или всех чатов выполнит этот компьютер.
    pub(crate) fn run_waiting_here(&mut self, target_id: Option<&str>) {
        let mut queue = std::mem::take(&mut self.claude.queue);
        let mut refused = Vec::new();
        for request in queue.iter_mut().filter(|request| request.server) {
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

    pub(crate) fn stop_claude(&mut self, target_id: &str) {
        let queued: VecDeque<Request> = {
            let (stopped, kept) = std::mem::take(&mut self.claude.queue)
                .into_iter()
                .partition(|request| request.target_id == target_id);
            self.claude.queue = kept;
            stopped
        };
        let (stopped, kept): (Vec<Run>, Vec<Run>) = std::mem::take(&mut self.claude.runs)
            .into_iter()
            .partition(|run| run.request.target_id == target_id);
        self.claude.runs = kept;
        let requests = stopped.iter().map(|run| run.request.clone()).chain(queued);
        for request in requests.collect::<Vec<_>>() {
            self.finish_claude(&request, Err("Работа остановлена.".to_owned()), None);
        }
    }

    pub(crate) fn tick_claude(&mut self) {
        if self.claude.runs.is_empty() && self.claude.queue.is_empty() {
            return;
        }
        // Узел могли удалить с карты во время работы.
        let alive = |id: &str| self.canvas.objects.iter().any(|object| object.id == id);
        self.claude.runs.retain(|run| alive(&run.request.target_id));
        self.claude.queue.retain(|request| alive(&request.target_id));

        let mut finished = Vec::new();
        for run in &mut self.claude.runs {
            while let Some(event) = run.poll() {
                if let Event::Finished { result, session } = event {
                    let step = (!session.is_empty()).then(|| ClaudeStep {
                        session,
                        folder: run.request.place(),
                        message: run.last_message.clone(),
                    });
                    finished.push((run.request.clone(), result, step));
                    break;
                }
            }
        }
        for (request, result, step) in finished {
            let index = self.claude.runs.iter().position(|run| run.request.request_id == request.request_id);
            let (resumed, seen) = index
                .map(|index| self.claude.runs.remove(index))
                .map(|mut run| (run.resumed.take(), std::mem::take(&mut run.seen_state)))
                .unwrap_or_default();
            let lost = result.as_ref().is_err_and(|error| error.contains(run::LOST));
            if let (true, Some(session)) = (lost, resumed) {
                self.sidebar.forget_claude_session(&request.target_id, &session);
                self.claude.queue.push_front(request);
                continue;
            }
            if step.is_some() {
                self.sidebar.set_seen_state(&request.target_id, &request.chat_session, seen);
            }
            self.finish_claude(&request, result, step);
        }

        let ready = self.claude.links.ready();
        while self.claude.runs.len() < MAX_RUNS {
            let busy = |request: &Request| {
                self.claude
                    .runs
                    .iter()
                    .any(|run| run.request.target_id == request.target_id)
            };
            // Один чат ведёт один разговор: его сообщения идут строго по очереди.
            let Some(index) = self.claude.queue.iter().position(|request| !busy(request) && (!request.server || ready)) else {
                break;
            };
            let Some(asked) = self.claude.queue.remove(index) else {
                break;
            };
            let (start, words) = self.claude_start(&asked);
            let mut request = asked.clone();
            let target = SidebarTarget::resolve(&self.canvas.objects, Some(&asked.target_id));
            let state = self.node_state(&target, Some(&asked.chat_session));
            let seen = shared_map::hash(&state.as_str().into());
            let session = self.sidebar.session(&asked.target_id, &asked.chat_session);
            let known = matches!(start, Start::Continue(_)) && session.is_some_and(|session| session.seen_state == seen);
            let first: Vec<_> = (!known).then_some(state).into_iter().chain(words).collect();
            if !first.is_empty() {
                request.prompt = format!("{}\n\nНОВОЕ СООБЩЕНИЕ:\n{}", first.join("\n\n"), request.prompt);
            }
            request.system = self.node_rules(&target).unwrap_or_default();
            let resumed = match &start {
                Start::New => None,
                Start::Continue(session) => Some(session.clone()),
                Start::Branch(step) => Some(step.session.clone()),
            };
            request.system.push_str(place_instruction(request.server));
            if request.server {
                // Начатая задача больше не ждёт: после перезапуска она не должна выполниться второй раз.
                persistence::save_now(self);
            }
            let started = if request.server {
                self.claude
                    .links
                    .remote()
                    .map(|remote| Run::start_on_server(request.clone(), start, remote))
                    .ok_or_else(|| "Сервер отключился. Отправьте сообщение ещё раз.".to_owned())
            } else {
                self.claude_key().and_then(|key| Run::start(request.clone(), &start, key.as_deref()))
            };
            match started {
                Ok(mut run) => {
                    (run.request, run.resumed, run.seen_state) = (asked, resumed, seen);
                    self.claude.runs.push(run);
                }
                Err(error) => self.finish_claude(&request, Err(error), None),
            }
        }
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
        (Start::New, with_words(self.work_sample(target_id, session_id)))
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
            // Файлы остались на сервере, одинаковый путь здесь может вести к чужому файлу.
            Vec::new()
        } else {
            file_widgets(&text, Path::new(&request.folder))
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

/// Файлы, названные в ответе в обратных кавычках, показываются прямо в чате.
fn file_widgets(text: &str, folder: &Path) -> Vec<ChatWidget> {
    let mut found: Vec<std::path::PathBuf> = Vec::new();
    for name in text.split('`').skip(1).step_by(2).map(str::trim) {
        // Пустые и многострочные вставки — не пути; сетевые пути не открываем.
        if name.is_empty() || name.contains('\n') || name.starts_with("\\\\") || name.starts_with("//") {
            continue;
        }
        let path = folder.join(name);
        if found.len() < MAX_FILES && path.is_file() && !found.contains(&path) {
            found.push(path);
        }
    }
    found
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

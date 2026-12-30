//! Ход работы: очередь, запуск, остановка и завершение.

use super::*;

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
            !from_user
                && !request.from_user
                && !request.started
                && !request.again
                && request.in_session(&target.id, chat_session)
        });
        if let Some(waiting) = waiting {
            waiting.prompt.push_str(&format!("\n\n{prompt}"));
            let joined = waiting.request_id.clone();
            self.sidebar
                .close_cycle(&target.id, chat_session, request_id);
            self.sidebar.bind_cycle(&target.id, chat_session, &joined);
            return Ok(());
        }
        // Слова вместо кнопки «Разрешить» — отказ с пояснением.
        let decision = from_user
            .then(|| self.answer_with_words(&target.id, chat_session, &prompt))
            .flatten();
        let link = self.sidebar.node_config(&target.id).claude;
        // Помощник Поли только читает и думает: менять карту и файлы может она сама или агент узла.
        let outside = target.id == AGENT_ROOT_ID
            || !from_user
                && self
                    .sidebar
                    .session(&target.id, chat_session)
                    .is_some_and(|session| session.outside);
        // Исполнитель и его учётная запись живут на выбранном серверном устройстве.
        let server = self.claude.links.work_server().is_some();
        let folder = if server {
            self.node_folder(&target.id, true)
        } else {
            self.session_folder(&target.id, chat_session)?
        };
        let request = Request {
            request_id: request_id.to_owned(),
            target_id: target.id.clone(),
            chat_session: chat_session.to_owned(),
            event_id: event_id.to_owned(),
            prompt,
            codex: link.executor == Executor::Codex,
            system: String::new(),
            folder,
            from_user,
            access: if outside {
                ClaudeAccess::Read
            } else {
                link.access
            },
            autopilot: link.autopilot && !outside,
            allowed: if outside { Vec::new() } else { link.allowed },
            // Помощник Поли тоже пользуется её плагинами, но только читает: за этим следит проверка шага.
            connections: if outside && target.id != AGENT_ROOT_ID {
                Vec::new()
            } else {
                link.connections
            },
            skills_off: link.skills_off,
            written: Vec::new(),
            attached: Vec::new(),
            meeting: self
                .sidebar
                .session(&target.id, chat_session)
                .is_some_and(|session| session.of_meeting()),
            map: !server || self.claude.links.map_is_shared(),
            server,
            hop,
            budget: None,
            before: None,
            own_folder: self.own_folder(&target.id),
            started: false,
            again: false,
            decision,
            alone: self
                .sidebar
                .session(&target.id, chat_session)
                .is_some_and(|session| session.own_work().is_some()),
        };
        // Ответ на вопрос агента раньше всего, что ждёт в этой сессии.
        if request.decision.is_some() {
            self.claude.queue.push_front(request);
        } else {
            self.claude.queue.push_back(request);
        }
        Ok(())
    }

    /// Человек решил не ждать сервер: ожидающие задачи этого чата или всех чатов выполнит этот компьютер.
    pub(crate) fn run_waiting_here(&mut self, target_id: Option<&str>) {
        let mut queue = std::mem::take(&mut self.claude.queue);
        let mut refused = Vec::new();
        // Начатая работа уже идёт на сервере: второй раз здесь её не выполняют.
        for request in queue
            .iter_mut()
            .filter(|request| request.server && !request.started)
        {
            if target_id.is_some_and(|id| id != request.target_id) {
                continue;
            }
            match self.folder_here(&request.target_id) {
                Ok(folder) => (request.server, request.map, request.folder) = (false, true, folder),
                Err(error) => refused.push((request.clone(), error)),
            }
        }
        queue.retain(|request| {
            !refused
                .iter()
                .any(|(other, _)| other.request_id == request.request_id)
        });
        self.claude.queue = queue;
        for (request, error) in refused {
            self.finish_claude(&request, Err(error), None);
        }
        persistence::save_now(self);
    }

    /// Останавливает работу открытой сессии.
    pub(crate) fn stop_claude(&mut self, target_id: &str) {
        let session = self
            .sidebar
            .shown_session(target_id)
            .map(|session| session.id.clone())
            .unwrap_or_default();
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
        let requests: Vec<_> = stopped
            .iter()
            .map(|run| run.request.clone())
            .chain(queued)
            .collect();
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
        let alive = |id: &str| {
            id == AGENT_ROOT_ID || self.canvas.objects.iter().any(|object| object.id == id)
        };
        let (runs, gone): (Vec<Run>, Vec<Run>) = std::mem::take(&mut self.claude.runs)
            .into_iter()
            .partition(|run| alive(&run.request.target_id));
        self.claude.runs = runs;
        gone.into_iter().for_each(Run::cancel);
        self.claude
            .queue
            .retain(|request| alive(&request.target_id));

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
                    let step = ClaudeStep {
                        session: session.clone(),
                        folder: run.request.place(),
                        message: String::new(),
                        total: run.request.before.unwrap_or_default(),
                    };
                    opened.push((
                        run.request.target_id.clone(),
                        run.request.chat_session.clone(),
                        step,
                    ));
                }
                if let Event::Finished {
                    result,
                    session,
                    asked,
                } = event
                {
                    let step = (!session.is_empty()).then(|| ClaudeStep {
                        session,
                        folder: run.request.place(),
                        message: run.last_message.clone(),
                        total: run.total,
                    });
                    let used = Usage::of_run(run.total, run.request.before, run.own);
                    spent.push((
                        run.request.target_id.clone(),
                        run.request.chat_session.clone(),
                        used,
                        run.plan,
                    ));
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
            self.sidebar
                .add_usage(&node, &session, usage, plan, false, 0);
        }
        for (mut request, result, step, asked) in finished {
            let index = self
                .claude
                .runs
                .iter()
                .position(|run| run.request.request_id == request.request_id);
            let (resumed, seen) = index
                .map(|index| self.claude.runs.remove(index))
                .map(|mut run| (run.resumed.take(), std::mem::take(&mut run.seen_state)))
                .unwrap_or_default();
            let lost = result
                .as_ref()
                .is_err_and(|error| error.contains(run::LOST));
            let known = || {
                self.sidebar
                    .session(&request.target_id, &request.chat_session)?
                    .claude
                    .clone()
            };
            if let (true, Some(session)) =
                (lost, resumed.or_else(|| known().map(|step| step.session)))
            {
                self.sidebar
                    .forget_claude_session(&request.target_id, &session);
                request.started = false;
                self.claude.queue.push_front(request);
                continue;
            }
            if result
                .as_ref()
                .is_err_and(|error| error.contains(run::INTERRUPTED))
            {
                self.continue_interrupted(request);
                continue;
            }
            if step.is_some() {
                self.sidebar
                    .set_seen_state(&request.target_id, &request.chat_session, seen);
            }
            if let Some(asked) = asked {
                if let Some(step) = step {
                    self.sidebar
                        .set_claude_step(&request.target_id, &request.chat_session, step);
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
            let before = session
                .filter(|_| matches!(start, Start::Continue(_)))
                .map_or("", |session| session.seen_state.as_str());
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
                request.prompt = format!(
                    "{}\n\nНОВОЕ СООБЩЕНИЕ:\n{}",
                    first.join("\n\n"),
                    request.prompt
                );
            }
            if request.decision.is_some() {
                // Продолжение с того же шага: новое сообщение отменило бы его.
                request.prompt.clear();
            }
            request.system = self
                .node_rules(&target)
                .unwrap_or_else(|| crate::app::poly_helper::RULES.to_owned());
            request.attached = self.attached_files(&asked.target_id, &asked.chat_session);
            asked.before = match &start {
                Start::New => None,
                Start::Continue(_) => Some(
                    session
                        .and_then(|session| session.claude.as_ref())
                        .map(|step| step.total)
                        .unwrap_or_default(),
                ),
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
                self.claude_key()
                    .and_then(|key| Run::start(request.clone(), &start, key.as_deref()))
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

    /// Следующая работа: внутри сессии строго по порядку, а человек не ждёт работ,
    /// которые агенты начали сами.
    pub(super) fn next_request(&self, ready: bool) -> Option<usize> {
        let runs = &self.claude.runs;
        let own_work = runs.iter().filter(|run| !run.request.by_person()).count();
        let queue = &self.claude.queue;
        queue.iter().enumerate().position(|(index, request)| {
            let same =
                |other: &Request| other.in_session(&request.target_id, &request.chat_session);
            if request.server && !ready
                || runs.iter().any(|run| same(&run.request))
                || queue.iter().take(index).any(same)
            {
                return false;
            }
            // Пока человек не ответил на вопрос агента, остальное в этой сессии ждёт.
            let session = self
                .sidebar
                .session(&request.target_id, &request.chat_session);
            if session.is_some_and(|session| session.approval.is_some()) {
                return false;
            }
            let from_user = queue.iter().any(|other| same(other) && other.by_person());
            request.started
                || has_place(runs.len(), own_work, from_user)
                    && !run::in_use(&self.claude_start(request).0)
        })
    }

    /// Прерванная работа продолжается один раз, в своей сессии.
    pub(super) fn continue_interrupted(&mut self, mut request: Request) {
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
    pub(super) fn claude_start(&self, request: &Request) -> (Start, Option<String>) {
        let here = |step: &&ClaudeStep| {
            step.folder == request.place() && step.session.starts_with("codex:") == request.codex
        };
        let (target_id, session_id) = (&request.target_id, &request.chat_session);
        let Some(session) = self.sidebar.session(target_id, session_id) else {
            return (Start::New, None);
        };
        if let Some(step) = session.claude.as_ref().filter(here) {
            let heard =
                |message: &SidebarMessage| message.claude.as_ref().is_some_and(|step| here(&step));
            let words = self.missed_words(target_id, session_id, &request.event_id, heard);
            return (Start::Continue(step.session.clone()), words);
        }
        let words = self.missed_words(target_id, session_id, &request.event_id, |_| false);
        let with_words = |first: Option<String>| {
            let parts: Vec<_> = first.into_iter().chain(words.clone()).collect();
            (!parts.is_empty()).then(|| parts.join("\n\n"))
        };
        if let Some(event_id) = &session.branch {
            let messages = self
                .sidebar
                .chats
                .get(&request.target_id)
                .map_or(&[][..], Vec::as_slice);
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
            let quoted = with_words(Some(format!(
                "Сообщение, от которого начата ветка:\n{}",
                source.text
            )));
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

    pub(super) fn finish_claude(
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
        let widgets =
            if status == SessionStatus::Error && !request.server && text.contains(run::CONNECT) {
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
        let message = self.sidebar.chats.get_mut(target_id).and_then(|messages| {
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

//! Claude Code в разделе настроек «Аккаунты»: установка, вход по подписке либо свой ключ API.
//!
//! Входит всегда сам пользователь через Claude Code и страницу Anthropic. Polygram не
//! показывает своей формы входа, не видит пароль и не читает сохранённый вход.

mod install;
mod sign_in;

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::Ui;
use egui_lucide::Lucide;
use polygram_canvas::Theme;
use serde_json::Value as JsonValue;

use super::run::{program, stop};
use crate::app::accounts::{choice, Page, CLAUDE};
use crate::app::guide;
use crate::app::sidebar::model::AGENT_ROOT_ID;
use crate::app::{design, paths, persistence, voice, PolygramApp};
use install::Install;
use sign_in::{SignIn, Step};

const SIGN_IN: &str = "claude auth login";
/// Первый запуск бывает долгим: антивирус проверяет большую программу целиком.
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);

/// Под каким входом сейчас работает Claude Code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Login {
    Missing,
    SignedOut,
    Subscription,
    ApiKey,
    Other,
    /// Claude Code есть, но о входе не ответил: это не то же самое, что «вход не выполнен».
    Unknown(String),
}

impl Login {
    fn text(&self) -> &str {
        match self {
            Self::Missing => "Claude Code на этом компьютере не найден",
            Self::SignedOut => "Claude Code установлен, вход не выполнен",
            Self::Subscription => "Вход по подписке выполнен",
            Self::ApiKey => "Вход ключом API: оплата с баланса, а не из подписки",
            Self::Other => "Claude Code работает через другого поставщика",
            Self::Unknown(reason) => reason,
        }
    }
}

#[derive(Default)]
pub(super) struct Connect {
    login: Option<Login>,
    check: Option<Receiver<Login>>,
    /// Проверку попросил человек или закончился вход: итог нужно назвать словами.
    explain_check: bool,
    sign_in: Option<SignIn>,
    install: Option<Install>,
    /// Готовый исполнитель раскрыт: можно сменить вход или выйти.
    changing: bool,
    /// Человек нажал «Выйти» и ещё не подтвердил.
    leaving: bool,
    /// Установка или вход сорвались: видна команда для PowerShell.
    failed: bool,
    pub(super) key_input: String,
    pub(super) has_key: bool,
    /// Команда для входа без Polygram.
    sign_in_command: String,
    notice: String,
}

impl Connect {
    pub(super) fn show(&mut self) {
        self.notice.clear();
        (self.changing, self.leaving, self.failed) = (false, false, false);
        self.has_key = voice::key_store::load_claude_key().is_some();
        self.sign_in_command = sign_in_command();
        self.refresh(false);
    }

    fn ready(&self, own_key: bool) -> bool {
        if own_key {
            self.has_key && !matches!(self.login, None | Some(Login::Missing))
        } else {
            self.login == Some(Login::Subscription)
        }
    }

    #[cfg(test)]
    pub(super) fn login_for_tests(&mut self, ready: bool) {
        *self = Self {
            login: Some(if ready {
                Login::Subscription
            } else {
                Login::SignedOut
            }),
            ..Self::default()
        };
    }

    fn refresh(&mut self, explain: bool) {
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(current_login());
        });
        self.check = Some(receiver);
        self.explain_check = explain;
    }

    /// Возвращает `true`, пока ждёт ответа Claude Code.
    fn tick(&mut self) -> bool {
        while let Some(step) = self.sign_in.as_mut().and_then(SignIn::poll) {
            match step {
                Step::Saved => self.refresh(true),
                Step::Finished(result) => {
                    self.sign_in = None;
                    match result {
                        Ok(()) if self.check.is_none() => self.refresh(true),
                        Ok(()) => {}
                        Err(reason) => {
                            self.notice = reason;
                            self.failed = true;
                        }
                    }
                }
            }
        }
        match self.install.as_mut().and_then(Install::poll) {
            Some(Ok(())) => {
                self.install = None;
                self.login = Some(Login::SignedOut);
                self.sign_in_command = sign_in_command();
                self.start_sign_in();
            }
            Some(Err(reason)) => {
                self.install = None;
                self.notice = reason;
                self.failed = true;
            }
            None => {}
        }
        if let Some(check) = &self.check {
            match check.try_recv() {
                Ok(login) => {
                    self.check = None;
                    self.show_login(login);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.check = None,
            }
        }
        self.check.is_some() || self.sign_in.is_some() || self.install.is_some()
    }

    fn show_login(&mut self, login: Login) {
        if std::mem::take(&mut self.explain_check) {
            self.notice = match &login {
                Login::Subscription => "Готово: Claude Code подключён.",
                Login::SignedOut => {
                    "Claude Code ответил, что входа нет. Нажмите «Войти по подписке» и после страницы в браузере дождитесь ответа в этом окне."
                }
                _ => "",
            }
            .to_owned();
        }
        self.login = Some(login);
    }

    /// Запускает собственный вход Claude Code. Страницу Anthropic в браузере открывает он сам.
    fn start_sign_in(&mut self) {
        self.notice.clear();
        match program().and_then(|program| SignIn::start(&program)) {
            Ok(sign_in) => self.sign_in = Some(sign_in),
            Err(error) => {
                self.notice = error;
                self.failed = true;
            }
        }
    }

    fn start_install(&mut self) {
        self.notice.clear();
        self.failed = false;
        match Install::start() {
            Ok(install) => self.install = Some(install),
            Err(error) => {
                self.notice = error;
                self.failed = true;
            }
        }
    }

    /// Выход выполняет сам Claude Code, затем вход проверяется заново.
    fn sign_out(&mut self) {
        (self.leaving, self.changing) = (false, false);
        self.notice.clear();
        self.login = None;
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            if let Ok(program) = program() {
                let mut command = paths::hidden_command(&program.to_string_lossy());
                command.args(["auth", "logout"]);
                own_account(&mut command, None);
                let _ = answer(command, CHECK_TIMEOUT);
            }
            let _ = sender.send(current_login());
        });
        self.check = Some(receiver);
        self.explain_check = false;
    }
}

/// Запуск не наследует ни сессию, из которой открыт Polygram, ни чужой ключ: заданный на
/// компьютере `ANTHROPIC_API_KEY` иначе заменил бы подписку. Свой ключ виден только этому запуску.
pub(super) fn own_account(command: &mut Command, key: Option<&str>) {
    for name in [
        "CLAUDECODE",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_ENTRYPOINT",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
    ] {
        command.env_remove(name);
    }
    if let Some(key) = key {
        command.env("ANTHROPIC_API_KEY", key);
    }
}

fn current_login() -> Login {
    let Ok(program) = program() else {
        return Login::Missing;
    };
    let mut command = paths::hidden_command(&program.to_string_lossy());
    command.args(["auth", "status"]);
    own_account(&mut command, None);
    match answer(command, CHECK_TIMEOUT) {
        Ok(status) => parse_login(&status),
        Err(reason) => Login::Unknown(reason),
    }
}

/// Короткий ответ программы. Зависшую останавливает, чтобы проверку можно было повторить.
fn answer(mut command: Command, timeout: Duration) -> Result<String, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Claude Code не запустился: {error}"))?;
    let output = child.stdout.take();
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut output) = output {
            let _ = output.read_to_end(&mut text);
        }
        let _ = sender.send(String::from_utf8_lossy(&text).into_owned());
    });
    let started = Instant::now();
    let text = receiver.recv_timeout(timeout);
    stop(&mut child);
    text.map_err(|_| {
        format!(
            "Claude Code не ответил за {} с. Нажмите «Проверить» ещё раз.",
            started.elapsed().as_secs()
        )
    })
}

fn parse_login(status: &str) -> Login {
    // До ответа программа может напечатать предупреждение.
    let json = status.find('{').map_or("", |start| &status[start..]);
    let Some(Ok(status)) = serde_json::Deserializer::from_str(json)
        .into_iter::<JsonValue>()
        .next()
    else {
        return Login::Unknown(
            "Claude Code не сообщил, выполнен ли вход. Обновите его и проверьте снова.".to_owned(),
        );
    };
    match status["authMethod"].as_str() {
        Some("claude.ai" | "oauth_token") => Login::Subscription,
        Some("api_key" | "api_key_helper") => Login::ApiKey,
        Some("third_party") => Login::Other,
        _ => Login::SignedOut,
    }
}

/// Команда для терминала. Установщик не всегда добавляет Claude Code в PATH,
/// тогда короткое имя в PowerShell не сработало бы.
fn sign_in_command() -> String {
    let Ok(program) = program() else {
        return SIGN_IN.to_owned();
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path).any(|directory| {
        ["claude.exe", "claude.cmd"]
            .iter()
            .any(|name| directory.join(name).is_file())
    });
    if found {
        SIGN_IN.to_owned()
    } else {
        format!("& \"{}\" auth login", program.display())
    }
}

impl super::ClaudeState {
    #[cfg(test)]
    pub(crate) fn signed_out_for_tests(&mut self) {
        (self.connect.login, self.connect.check) = (Some(Login::SignedOut), None);
    }

    /// Claude Code ещё не установлен.
    pub(crate) fn connect_missing(&self) -> bool {
        self.connect.login == Some(Login::Missing)
    }

    /// Идёт установка или вход: человек занят ими.
    pub(crate) fn connecting(&self) -> bool {
        self.connect.install.is_some() || self.connect.sign_in.is_some()
    }
}

impl PolygramApp {
    /// Есть кому поручать работу: Claude Code подключён или выбрана модель Поли.
    pub(crate) fn executor_ready(&self) -> bool {
        self.sidebar.poly_executes
            || self.claude.connect.ready(self.sidebar.claude_own_key)
            || self
                .sidebar
                .node_configs
                .get(AGENT_ROOT_ID)
                .is_some_and(|config| {
                    config.claude.enabled && config.claude.executor == super::Executor::Codex
                })
    }

    /// Claude Code готов работать здесь или на сервере.
    pub(crate) fn claude_works(&self) -> bool {
        self.claude.links.work_server().is_some()
            || self.claude.connect.ready(self.sidebar.claude_own_key)
    }

    fn use_own_key(&mut self, own_key: bool) {
        if self.sidebar.claude_own_key != own_key {
            self.sidebar.claude_own_key = own_key;
            persistence::save_now(self);
        }
    }
}

/// Карточка Claude Code: показывает только следующий шаг.
pub(crate) fn render(app: &mut PolygramApp, ui: &mut Ui) {
    if app.claude.connect.tick() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(200));
    }
    let theme = app.canvas.theme;
    let own_key = app.sidebar.claude_own_key;
    let connect = &mut app.claude.connect;
    let ready = connect.ready(own_key);
    let changing = connect.changing;
    if ready || connect.login.is_none() || connect.check.is_some() {
        ui.horizontal(|ui| {
            design::label(
                ui,
                &theme,
                match (ready, own_key) {
                    (true, false) => "Claude Code: вход по подписке",
                    (true, true) => "Claude Code: работает по ключу, оплата с баланса ключа",
                    (false, _) => "Claude Code: проверяю вход…",
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ready
                    && crate::app::controls::plain(
                        ui,
                        if changing {
                            "Свернуть"
                        } else {
                            "Изменить"
                        },
                    )
                    .clicked()
                {
                    connect.changing = !changing;
                    connect.leaving = false;
                }
            });
        });
        if !ready || !changing {
            show_notice(ui, &theme, connect);
            return;
        }
        ui.add_space(8.0);
    }
    if connect.leaving {
        render_leaving(ui, &theme, connect);
        return;
    }
    let (mut subscription, mut key) = (false, false);
    let missing = connect.login == Some(Login::Missing);
    if connect.install.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            design::label(
                ui,
                &theme,
                "Устанавливаю Claude Code. Обычно это минута или две.",
            );
            if crate::app::controls::plain(ui, "Отменить").clicked() {
                connect.install = None;
            }
        });
    } else if connect.sign_in.is_some() {
        ui.horizontal(|ui| {
            design::label(ui, &theme, "Завершите вход в браузере.");
            if let Some(url) = connect
                .sign_in
                .as_ref()
                .and_then(|sign_in| sign_in.url.clone())
            {
                crate::app::controls::link_to(ui, "Открыть страницу входа", &url);
            }
            if crate::app::controls::plain(ui, "Отменить").clicked() {
                connect.sign_in = None;
            }
        });
    } else {
        choice(
            ui,
            &theme,
            "Claude Code",
            "Файлы, сайты, таблицы. По подписке Claude или ключу",
            !ready,
            |ui| {
                key = crate::app::controls::plain(ui, "Есть ключ").clicked();
                let label = if missing {
                    "Установить и войти"
                } else {
                    "Войти по подписке"
                };
                if ready && !own_key {
                    connect.leaving = crate::app::controls::plain(ui, "Выйти").clicked();
                } else {
                    let button = crate::app::controls::main(ui, label);
                    guide::mark_response(ui, "connect:workers", &button);
                    subscription = button.clicked();
                }
            },
        );
    }
    if let Some(Login::Other | Login::ApiKey | Login::Unknown(_)) = &connect.login {
        ui.add_space(8.0);
        design::muted(ui, &theme, connect.login.as_ref().map_or("", Login::text));
        if crate::app::controls::plain(ui, "Проверить").clicked() {
            connect.refresh(true);
        }
    }
    show_notice(ui, &theme, connect);
    if connect.failed {
        ui.add_space(8.0);
        crate::app::controls::section("Сделать это вручную").show(ui, |ui| {
            design::muted(
                ui,
                &theme,
                "Выполните команду в PowerShell, затем нажмите «Проверить»:",
            );
            command_line(
                ui,
                &theme,
                if missing {
                    install::COMMAND
                } else {
                    &connect.sign_in_command
                },
            );
            if crate::app::controls::plain(ui, "Проверить").clicked() {
                connect.refresh(true);
            }
        });
    }
    if subscription {
        connect.changing = false;
        if missing {
            connect.start_install();
        } else if connect.login == Some(Login::Subscription) {
            connect.notice.clear();
        } else {
            connect.start_sign_in();
        }
        app.use_own_key(false);
    } else if key {
        app.accounts.page = Some(Page::ClaudeKey);
    }
}

fn show_notice(ui: &mut Ui, theme: &Theme, connect: &Connect) {
    if !connect.notice.is_empty() {
        ui.add_space(8.0);
        design::label(ui, theme, &connect.notice);
    }
}

fn render_leaving(ui: &mut Ui, theme: &Theme, connect: &mut Connect) {
    design::label(
        ui,
        theme,
        "Выйти из Claude Code? Вход закроется на всём компьютере, не только в Polygram.",
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if crate::app::controls::main(ui, "Остаться").clicked() {
            connect.leaving = false;
        }
        if crate::app::controls::plain(ui, "Выйти").clicked() {
            connect.sign_out();
        }
    });
}

/// Страница ключа. Возвращает `true`, когда ключ сохранён или удалён.
pub(crate) fn render_key(app: &mut PolygramApp, ui: &mut Ui) -> bool {
    let theme = app.canvas.theme;
    let connect = &mut app.claude.connect;
    design::section_title(ui, &theme, "Ключ Claude Console");
    ui.add_space(8.0);
    CLAUDE.render(ui, &theme);
    let field = ui.add(
        crate::app::controls::field(&mut connect.key_input)
            .password(true)
            .hint_text(if connect.has_key {
                "••••••••••••"
            } else {
                "Вставьте ключ"
            }),
    );
    guide::mark(ui, "key:field", field.rect);
    ui.add_space(8.0);
    let mut own_key = None;
    ui.horizontal(|ui| {
        if crate::app::controls::main(
            ui,
            if connect.has_key {
                "Заменить"
            } else {
                "Сохранить"
            },
        )
        .clicked()
        {
            match voice::key_store::save_claude_key(&connect.key_input) {
                Ok(()) => own_key = Some(true),
                Err(error) => connect.notice = error,
            }
        }
        if connect.has_key && crate::app::controls::plain(ui, "Удалить").clicked() {
            match voice::key_store::delete_claude_key() {
                Ok(()) => own_key = Some(false),
                Err(error) => connect.notice = error,
            }
        }
    });
    design::muted(ui, &theme, voice::key_store::WHERE_KEPT);
    show_notice(ui, &theme, connect);
    let Some(own_key) = own_key else { return false };
    connect.key_input.clear();
    connect.has_key = own_key;
    connect.changing = false;
    app.use_own_key(own_key);
    true
}

/// Команда для терминала с кнопкой копирования.
fn command_line(ui: &mut Ui, theme: &Theme, command: &str) {
    ui.horizontal(|ui| {
        design::mono(ui, theme, command);
        if crate::app::controls::icon(ui, Lucide::Copy, "Скопировать").clicked() {
            ui.ctx().copy_text(command.to_owned());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{drawn, test_app};

    #[test]
    fn login_is_read_from_claude_code_itself() {
        for (method, login) in [
            ("claude.ai", Login::Subscription),
            ("oauth_token", Login::Subscription),
            ("api_key", Login::ApiKey),
            ("third_party", Login::Other),
            ("none", Login::SignedOut),
        ] {
            let status = format!(r#"{{"loggedIn": true, "authMethod": "{method}"}}"#);
            assert_eq!(parse_login(&status), login);
        }
        assert_eq!(
            parse_login("warning\n{\"authMethod\": \"claude.ai\"}\n"),
            Login::Subscription
        );
        assert!(matches!(parse_login(""), Login::Unknown(_)));
    }

    #[test]
    fn hung_program_does_not_block_the_next_check() {
        let mut command = paths::hidden_command("ping");
        command.args(["-n", "30", "127.0.0.1"]);
        let started = Instant::now();
        assert!(answer(command, Duration::from_millis(300)).is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn requested_check_always_answers_in_words() {
        let mut connect = Connect {
            explain_check: true,
            ..Default::default()
        };
        connect.show_login(Login::SignedOut);
        assert!(connect.notice.contains("входа нет"));
        connect.explain_check = true;
        connect.show_login(Login::Subscription);
        assert!(connect.notice.contains("подключён"));
    }

    #[test]
    fn foreign_key_never_replaces_the_subscription() {
        let value = |key: Option<&str>| {
            let mut command = Command::new("claude");
            command.env("ANTHROPIC_API_KEY", "foreign");
            own_account(&mut command, key);
            let found = command
                .get_envs()
                .find(|(name, _)| *name == "ANTHROPIC_API_KEY");
            found.and_then(|(_, value)| value.map(|value| value.to_owned()))
        };
        assert_eq!(value(None), None);
        assert_eq!(value(Some("own")), Some("own".into()));
    }

    #[test]
    fn card_offers_only_the_next_step() {
        let (mut app, directory) = test_app("claude_connect");
        let mut shown = |login: Login, own_key: bool, has_key: bool| {
            app.sidebar.claude_own_key = own_key;
            app.claude.connect = Connect {
                login: Some(login),
                has_key,
                ..Default::default()
            };
            drawn(&mut app, 560.0, render)
        };
        let new = shown(Login::Missing, false, false);
        assert!(
            new.contains("Установить и войти") && new.contains("Есть ключ"),
            "{new}"
        );
        assert!(
            !new.contains(install::COMMAND),
            "команда нужна только после сбоя: {new}"
        );
        let out = shown(Login::SignedOut, false, false);
        assert!(
            out.contains("Войти по подписке") && out.contains("Рекомендуем"),
            "{out}"
        );
        let ready = shown(Login::Subscription, false, false);
        assert!(
            ready.contains("вход по подписке") && !ready.contains("Есть ключ"),
            "{ready}"
        );
        let key = shown(Login::SignedOut, true, true);
        assert!(key.contains("оплата с баланса ключа"), "{key}");
        let lost = shown(Login::SignedOut, true, false);
        assert!(lost.contains("Есть ключ"), "ключа больше нет: {lost}");
        app.claude.connect = Connect {
            login: Some(Login::Subscription),
            changing: true,
            leaving: true,
            ..Default::default()
        };
        let leaving = drawn(&mut app, 560.0, render);
        assert!(
            leaving.contains("на всём компьютере") && leaving.contains("Остаться"),
            "{leaving}"
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove connect directory");
    }
}

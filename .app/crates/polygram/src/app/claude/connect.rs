//! Окно «Подключение Claude Code»: как войти по своей подписке либо указать свой ключ API.
//!
//! Входит всегда сам пользователь через Claude Code и страницу Anthropic. Polygram не
//! показывает своей формы входа, не видит пароль и не читает сохранённый вход.

mod sign_in;

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::{Margin, Ui};
use egui_lucide::Lucide;
use polygram_canvas::Theme;
use serde_json::Value as JsonValue;

use super::run::{program, stop};
use sign_in::{SignIn, Step};
use crate::app::{design, paths, persistence, voice, PolygramApp};

const INSTALL: &str = "irm https://claude.ai/install.ps1 | iex";
const SIGN_IN: &str = "claude auth login";
/// Первый запуск бывает долгим: антивирус проверяет большую программу целиком.
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
const KEYS_PAGE: &str = "https://platform.claude.com/settings/keys";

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
    pub(super) open: bool,
    login: Option<Login>,
    check: Option<Receiver<Login>>,
    /// Проверку попросил человек или закончился вход: итог нужно назвать словами.
    explain_check: bool,
    sign_in: Option<SignIn>,
    key_input: String,
    has_key: bool,
    /// Команда для входа без Polygram.
    sign_in_command: String,
    notice: String,
}

impl Connect {
    pub(super) fn show(&mut self) {
        self.open = true;
        self.notice.clear();
        self.has_key = voice::key_store::load_claude_key().is_some();
        self.sign_in_command = sign_in_command();
        self.refresh(false);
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
                        Err(reason) => self.notice = reason,
                    }
                }
            }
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
        self.check.is_some() || self.sign_in.is_some()
    }

    fn show_login(&mut self, login: Login) {
        if std::mem::take(&mut self.explain_check) {
            self.notice = match &login {
                Login::Subscription => "Готово: Claude Code подключён.",
                Login::SignedOut => {
                    "Claude Code ответил, что входа нет. Нажмите «Войти» и после страницы в браузере дождитесь ответа в этом окне."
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
            Err(error) => self.notice = error,
        }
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
        format!("Claude Code не ответил за {} с. Нажмите «Проверить» ещё раз.", started.elapsed().as_secs())
    })
}

fn parse_login(status: &str) -> Login {
    // До ответа программа может напечатать предупреждение.
    let json = status.find('{').map_or("", |start| &status[start..]);
    let Some(Ok(status)) = serde_json::Deserializer::from_str(json).into_iter::<JsonValue>().next() else {
        return Login::Unknown("Claude Code не сообщил, выполнен ли вход. Обновите его и проверьте снова.".to_owned());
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
    let found = std::env::split_paths(&path)
        .any(|directory| ["claude.exe", "claude.cmd"].iter().any(|name| directory.join(name).is_file()));
    if found {
        SIGN_IN.to_owned()
    } else {
        format!("& \"{}\" auth login", program.display())
    }
}

pub(crate) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    if !app.claude.connect.open {
        return;
    }
    if app.claude.connect.tick() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    let theme = app.canvas.theme;
    let mut own_key = app.sidebar.claude_own_key;
    let connect = &mut app.claude.connect;
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut server = false;
    egui::Modal::new(egui::Id::new("claude_connect_window"))
        .backdrop_color(egui::Color32::from_black_alpha(
            polygram_canvas::modal::MODAL_OVERLAY_ALPHA,
        ))
        .frame(design::window_frame(&theme))
        .show(ctx, |ui| {
            egui::Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.set_width(468.0);
                ui.horizontal(|ui| {
                    design::window_title(ui, &theme, "Подключение Claude Code");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close |= design::icon_button(ui, &theme, Lucide::X, "Закрыть").clicked();
                    });
                });
                ui.add_space(10.0);
                ui.radio_value(&mut own_key, false, "По подписке Claude");
                ui.radio_value(&mut own_key, true, "Свой ключ API");
                ui.add_space(12.0);
                if own_key {
                    render_key(ui, &theme, connect);
                } else {
                    render_subscription(ui, &theme, connect);
                }
                if !connect.notice.is_empty() {
                    ui.add_space(8.0);
                    design::label(ui, &theme, &connect.notice);
                }
                ui.add_space(12.0);
                server = design::secondary_button(ui, &theme, "Claude Code на сервере").clicked();
            });
        });
    if server {
        app.claude.open_server();
    }
    if close || server {
        app.claude.connect.open = false;
        app.claude.connect.key_input.clear();
    }
    if own_key != app.sidebar.claude_own_key {
        app.sidebar.claude_own_key = own_key;
        app.claude.connect.notice.clear();
        persistence::save_now(app);
    }
}

fn render_subscription(ui: &mut Ui, theme: &Theme, connect: &mut Connect) {
    let login = connect.login.clone();
    let checking = connect.check.is_some();
    let ready = login == Some(Login::Subscription);
    ui.horizontal(|ui| {
        let color = if ready { theme.status_running } else { theme.status_deficit };
        if login.is_some() && !checking {
            design::status_dot(ui, color);
        }
        let text = login.as_ref().filter(|_| !checking).map_or("Проверяю вход…", Login::text);
        design::label(ui, theme, text);
    });
    ui.add_space(12.0);

    design::label(ui, theme, "1. Установите Claude Code");
    if login.as_ref().is_some_and(|login| *login != Login::Missing) {
        design::muted(ui, theme, "Уже установлен.");
    } else {
        design::muted(ui, theme, "Откройте PowerShell, вставьте команду и нажмите Enter.");
        command_line(ui, theme, INSTALL);
    }
    ui.add_space(12.0);

    design::label(ui, theme, "2. Войдите в свой аккаунт Claude");
    design::muted(
        ui,
        theme,
        "Claude Code откроет страницу Anthropic в браузере. Войдите в аккаунт с подпиской, разрешите доступ и вернитесь сюда.",
    );
    ui.horizontal(|ui| {
        let waiting = connect.sign_in.is_some();
        let label = if waiting { "Жду вход…" } else { "Войти" };
        ui.add_enabled_ui(!waiting && login != Some(Login::Missing), |ui| {
            if design::primary_button(ui, theme, label).clicked() {
                connect.start_sign_in();
            }
        });
        if waiting && design::secondary_button(ui, theme, "Отменить").clicked() {
            connect.sign_in = None;
        }
        if let Some(url) = connect.sign_in.as_ref().and_then(|sign_in| sign_in.url.clone()) {
            ui.hyperlink_to("Открыть страницу входа", url);
        }
    });
    design::muted(ui, theme, "Если браузер показал код, а не страницу успеха, выполните в PowerShell:");
    command_line(ui, theme, &connect.sign_in_command);
    ui.add_space(12.0);

    design::label(ui, theme, "3. Проверьте вход");
    ui.add_enabled_ui(!checking, |ui| {
        let label = if checking { "Проверяю…" } else { "Проверить" };
        if design::secondary_button(ui, theme, label).clicked() {
            connect.notice.clear();
            connect.refresh(true);
        }
    });
    ui.add_space(12.0);
    design::muted(
        ui,
        theme,
        "Агенты работают за счёт этой подписки. Вход хранит сам Claude Code: Polygram не видит ни пароль, ни вход.",
    );
    if std::env::var_os("ANTHROPIC_API_KEY").is_some() {
        design::muted(
            ui,
            theme,
            "На компьютере задан ANTHROPIC_API_KEY. Агентам Polygram его не передаёт, чтобы работала подписка.",
        );
    }
}

fn render_key(ui: &mut Ui, theme: &Theme, connect: &mut Connect) {
    design::muted(
        ui,
        theme,
        "Работа оплачивается с баланса ключа по тарифам API, подписка не расходуется. Claude Code тоже должен быть установлен.",
    );
    if connect.login == Some(Login::Missing) {
        ui.add_space(8.0);
        design::label(ui, theme, Login::Missing.text());
        command_line(ui, theme, INSTALL);
    }
    ui.add_space(8.0);
    ui.hyperlink_to("Создать ключ в Claude Console", KEYS_PAGE);
    ui.add_space(8.0);
    ui.add(
        egui::TextEdit::singleline(&mut connect.key_input)
            .password(true)
            .hint_text(if connect.has_key { "••••••••••••" } else { "Вставьте ключ API" })
            .desired_width(f32::INFINITY),
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let label = if connect.has_key { "Заменить ключ" } else { "Сохранить ключ" };
        if design::primary_button(ui, theme, label).clicked() {
            connect.notice = match voice::key_store::save_claude_key(&connect.key_input) {
                Ok(()) => {
                    connect.key_input.clear();
                    connect.has_key = true;
                    "Ключ сохранён в Диспетчере учётных данных Windows.".to_owned()
                }
                Err(error) => error,
            };
        }
        if connect.has_key && design::secondary_button(ui, theme, "Удалить").clicked() {
            connect.notice = match voice::key_store::delete_claude_key() {
                Ok(()) => {
                    connect.has_key = false;
                    "Сохранённый ключ удалён.".to_owned()
                }
                Err(error) => error,
            };
        }
    });
}

/// Команда для терминала с кнопкой копирования.
fn command_line(ui: &mut Ui, theme: &Theme, command: &str) {
    ui.horizontal(|ui| {
        design::mono(ui, theme, command);
        if design::icon_button(ui, theme, Lucide::Copy, "Скопировать").clicked() {
            ui.ctx().copy_text(command.to_owned());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{run_ui, test_app, viewport_input};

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
        assert_eq!(parse_login("warning\n{\"authMethod\": \"claude.ai\"}\n"), Login::Subscription);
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
        let mut connect = Connect { explain_check: true, ..Default::default() };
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
            let found = command.get_envs().find(|(name, _)| *name == "ANTHROPIC_API_KEY");
            found.and_then(|(_, value)| value.map(|value| value.to_owned()))
        };
        assert_eq!(value(None), None);
        assert_eq!(value(Some("own")), Some("own".into()));
    }

    #[test]
    fn window_explains_the_subscription_sign_in_step_by_step() {
        let (mut app, directory) = test_app("claude_connect");
        app.claude.connect.open = true;
        app.claude.connect.login = Some(Login::ApiKey);
        app.claude.connect.sign_in_command = SIGN_IN.to_owned();
        let context = egui::Context::default();
        let mut shown = String::new();
        for _ in 0..3 {
            let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            let output = run_ui(&context, input, |ctx| render(&mut app, ctx));
            shown = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(format!("{}\n", text.galley.text())),
                    _ => None,
                })
                .collect();
        }
        for text in ["По подписке Claude", "Уже установлен.", SIGN_IN, "с баланса, а не из подписки"] {
            assert!(shown.contains(text), "{text}: {shown}");
        }
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove connect directory");
    }
}

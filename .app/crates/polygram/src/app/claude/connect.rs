//! Окно «Подключение Claude Code»: как войти по своей подписке либо указать свой ключ API.
//!
//! Входит всегда сам пользователь через Claude Code и страницу Anthropic. Polygram не
//! показывает своей формы входа, не видит пароль и не читает сохранённый вход.

use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use egui::{Margin, Ui};
use egui_lucide::Lucide;
use polygram_canvas::Theme;
use serde_json::Value as JsonValue;

use super::run::program;
use crate::app::{design, paths, persistence, voice, PolygramApp};

const INSTALL: &str = "irm https://claude.ai/install.ps1 | iex";
const SIGN_IN: &str = "claude auth login";
const KEYS_PAGE: &str = "https://platform.claude.com/settings/keys";

/// Под каким входом сейчас работает Claude Code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Login {
    Missing,
    SignedOut,
    Subscription,
    ApiKey,
    Other,
}

impl Login {
    fn text(self) -> &'static str {
        match self {
            Self::Missing => "Claude Code на этом компьютере не найден",
            Self::SignedOut => "Claude Code установлен, вход не выполнен",
            Self::Subscription => "Вход по подписке выполнен",
            Self::ApiKey => "Вход ключом API: оплата с баланса, а не из подписки",
            Self::Other => "Claude Code работает через другого поставщика",
        }
    }
}

#[derive(Default)]
pub(super) struct Connect {
    pub(super) open: bool,
    login: Option<Login>,
    check: Option<Receiver<Login>>,
    /// Открытое окно входа Claude Code.
    sign_in: Option<Child>,
    key_input: String,
    has_key: bool,
    notice: String,
}

impl Connect {
    pub(super) fn show(&mut self) {
        self.open = true;
        self.notice.clear();
        self.has_key = voice::key_store::load_claude_key().is_some();
        self.refresh();
    }

    fn refresh(&mut self) {
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(current_login());
        });
        self.check = Some(receiver);
    }

    /// Возвращает `true`, пока ждёт ответа Claude Code.
    fn tick(&mut self) -> bool {
        if let Some(child) = &mut self.sign_in {
            if !matches!(child.try_wait(), Ok(None)) {
                self.sign_in = None;
                self.refresh();
            }
        }
        if let Some(check) = &self.check {
            match check.try_recv() {
                Ok(login) => {
                    self.login = Some(login);
                    self.check = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.check = None,
            }
        }
        self.check.is_some() || self.sign_in.is_some()
    }

    /// Открывает собственный вход Claude Code в отдельном окне.
    fn start_sign_in(&mut self) {
        let started = program().and_then(|program| {
            let mut command = Command::new(program);
            command.args(["auth", "login"]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
            }
            own_account(&mut command, None);
            command
                .spawn()
                .map_err(|error| format!("Окно входа не открылось: {error}"))
        });
        match started {
            Ok(child) => {
                self.sign_in = Some(child);
                self.notice.clear();
            }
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
    command.args(["auth", "status"]).stdin(Stdio::null());
    own_account(&mut command, None);
    let output = command.output().map(|output| output.stdout).unwrap_or_default();
    parse_login(&String::from_utf8_lossy(&output))
}

fn parse_login(status: &str) -> Login {
    let status: JsonValue = serde_json::from_str(status).unwrap_or_default();
    match status["authMethod"].as_str() {
        Some("claude.ai" | "oauth_token") => Login::Subscription,
        Some("api_key" | "api_key_helper") => Login::ApiKey,
        Some("third_party") => Login::Other,
        _ => Login::SignedOut,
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
            });
        });
    if close {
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
    let login = connect.login;
    let ready = login == Some(Login::Subscription);
    ui.horizontal(|ui| {
        let color = if ready { theme.status_running } else { theme.status_deficit };
        if login.is_some() {
            design::status_dot(ui, color);
        }
        design::label(ui, theme, login.map_or("Проверяю вход…", Login::text));
    });
    ui.add_space(12.0);

    design::label(ui, theme, "1. Установите Claude Code");
    if login.is_some_and(|login| login != Login::Missing) {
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
        "Откроется окно Claude Code и страница Anthropic в браузере. Войдите в аккаунт с подпиской и разрешите доступ.",
    );
    ui.horizontal(|ui| {
        let waiting = connect.sign_in.is_some();
        let label = if waiting { "Жду вход…" } else { "Войти" };
        ui.add_enabled_ui(!waiting && login != Some(Login::Missing), |ui| {
            if design::primary_button(ui, theme, label).clicked() {
                connect.start_sign_in();
            }
        });
        design::muted(ui, theme, "или выполните сами:");
    });
    command_line(ui, theme, SIGN_IN);
    ui.add_space(12.0);

    design::label(ui, theme, "3. Проверьте вход");
    ui.add_enabled_ui(connect.check.is_none(), |ui| {
        if design::secondary_button(ui, theme, "Проверить").clicked() {
            connect.refresh();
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
        assert_eq!(parse_login(""), Login::SignedOut);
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

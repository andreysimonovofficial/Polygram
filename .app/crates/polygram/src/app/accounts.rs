//! Раздел настроек «Аккаунты»: чем думает Поли, кто исполняет работу и аккаунт Polygram.
//!
//! Новый человек видит два шага: подключить Поли и подключить исполнителей. Рекомендуемый
//! вариант уже выбран, остальные открываются по ссылке «Другие варианты».

use egui::{Align, CornerRadius, Layout, Margin, RichText, Stroke, Ui};
use polygram_canvas::Theme;

use super::settings_window::Section;
use super::voice::{self, ModelCapability, ModelProvider};
use super::{claude, design, persistence, PolygramApp};
use crate::app::guide;

const GEMINI: Guide = Guide {
    page: "https://aistudio.google.com/apikey",
    steps: &[
        "Откройте Google AI Studio и войдите в свой аккаунт Google.",
        "При первом входе примите условия Google.",
        "Нажмите «Create API key». Если Google спросит о проекте, подойдёт любой.",
        "Скопируйте ключ и вставьте его сюда.",
    ],
};
pub(crate) const CLAUDE: Guide = Guide {
    page: "https://platform.claude.com/settings/keys",
    steps: &[
        "Откройте Claude Console и войдите.",
        "Нажмите «Create key» и дайте ключу любое название.",
        "Скопируйте ключ: второй раз Anthropic его не покажет.",
        "Вставьте ключ сюда. Работа по нему оплачивается с баланса Claude Console.",
    ],
};

/// Как получить ключ: страница сервиса и шаги на ней.
pub(crate) struct Guide {
    pub(crate) page: &'static str,
    pub(crate) steps: &'static [&'static str],
}

impl Guide {
    pub(crate) fn render(&self, ui: &mut Ui, theme: &Theme) {
        steps(ui, theme, self.steps);
        ui.add_space(8.0);
        if crate::app::controls::plain(ui, "Открыть страницу").clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(self.page));
        }
        ui.add_space(12.0);
    }
}

pub(crate) fn steps(ui: &mut Ui, theme: &Theme, steps: &[&str]) {
    for (index, step) in steps.iter().enumerate() {
        ui.horizontal_top(|ui| {
            ui.label(
                RichText::new(format!("{}.", index + 1))
                    .size(14.0)
                    .color(theme.text_muted),
            );
            ui.add(egui::Label::new(RichText::new(*step).size(14.0).color(theme.text)).wrap());
        });
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Page {
    Gemini,
    LiteLlm,
    ClaudeKey,
}

#[derive(Default)]
pub(crate) struct Accounts {
    /// Открытая страница ключа; `None` — карточки.
    pub(crate) page: Option<Page>,
    other_minds: bool,
    other_workers: bool,
    codex_status: String,
}

impl Accounts {
    /// Раздел всегда открывается на карточках.
    pub(crate) fn show(&mut self) {
        *self = Self::default();
    }
}

pub(super) fn render(app: &mut PolygramApp, ui: &mut Ui) {
    if let Some(page) = app.accounts.page {
        render_page(app, ui, page);
        return;
    }
    let theme = app.canvas.theme;
    let ready = app.voice.poly_mind().is_some() && app.executor_ready();
    design::label(
        ui,
        &theme,
        if ready {
            "Поли и исполнители готовы."
        } else {
            "Подключите Поли и исполнителей, и можно работать."
        },
    );
    if ready && crate::app::controls::plain(ui, "Перейти к карте").clicked() {
        app.close_settings();
    }
    ui.add_space(12.0);
    card(ui, &theme, |ui| render_poly(app, ui));
    ui.add_space(12.0);
    card(ui, &theme, |ui| render_workers(app, ui));
    ui.add_space(12.0);
    card(ui, &theme, |ui| claude::render_account(app, ui));
}

pub(crate) fn card(ui: &mut Ui, theme: &Theme, contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(theme.input_bg)
        .stroke(Stroke::new(1.0, theme.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui);
        });
}

/// Вариант подключения: название с пояснением слева, действия справа.
pub(crate) fn choice(
    ui: &mut Ui,
    theme: &Theme,
    title: &str,
    about: &str,
    recommended: bool,
    actions: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            actions(ui);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    design::label(ui, theme, title);
                    if recommended {
                        design::muted(ui, theme, "Рекомендуем");
                    }
                });
                design::muted(ui, theme, about);
            });
        });
    });
}

fn render_poly(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    design::section_title(ui, &theme, "Поли");
    ui.add_space(8.0);
    let mind = app.voice.poly_mind();
    let other = app.accounts.other_minds;
    if let Some(mind) = mind {
        let trouble = voice::check_gemini(ui, &mut app.voice);
        ui.horizontal(|ui| {
            if trouble.is_some() {
                design::status_dot(ui, theme.status_deficit);
            }
            design::label(
                ui,
                &theme,
                trouble.unwrap_or_else(|| format!("Работает через {mind}")),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if crate::app::controls::plain(
                    ui,
                    if other {
                        "Свернуть"
                    } else {
                        "Изменить"
                    },
                )
                .clicked()
                {
                    app.accounts.other_minds = !other;
                }
            });
        });
        if !other {
            return;
        }
        ui.add_space(8.0);
    }
    choice(
        ui,
        &theme,
        "Gemini API",
        "Голос, текст и картинки по ключу Google",
        true,
        |ui| {
            let button = if mind.is_none() {
                crate::app::controls::main(ui, "Подключить")
            } else {
                crate::app::controls::plain(ui, "Ключ")
            };
            guide::mark_response(ui, "connect:poly", &button);
            if button.clicked() {
                app.accounts.page = Some(Page::Gemini);
            }
        },
    );
    if other {
        ui.add_space(8.0);
        choice(
            ui,
            &theme,
            "LiteLLM",
            "Свой сервер, через него другие модели",
            false,
            |ui| {
                if crate::app::controls::plain(ui, "Подключить").clicked() {
                    app.accounts.page = Some(Page::LiteLlm);
                }
            },
        );
    } else if crate::app::controls::link(ui, "Другие варианты").clicked() {
        app.accounts.other_minds = true;
    }
}

fn render_workers(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    design::section_title(ui, &theme, "Исполнители");
    ui.add_space(8.0);
    claude::render_executor(app, ui);
    ui.add_space(8.0);
    render_codex(app, ui);
    let chosen = app.sidebar.poly_executes;
    if app.accounts.other_workers || chosen {
        ui.add_space(8.0);
        choice(
            ui,
            &theme,
            "Модель Поли",
            "Отвечает, ведёт карту и читает приложенные файлы, программ не запускает",
            false,
            |ui| {
                let text = if chosen {
                    "Отменить выбор"
                } else {
                    "Выбрать"
                };
                if crate::app::controls::plain(ui, text).clicked() {
                    app.sidebar.poly_executes = !chosen;
                    persistence::save_now(app);
                }
            },
        );
    } else if crate::app::controls::link(ui, "Другие варианты").clicked() {
        app.accounts.other_workers = true;
    }
}

fn render_codex(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    choice(
        ui,
        &theme,
        "Codex",
        "Исполнитель OpenAI, вход через аккаунт ChatGPT",
        false,
        |ui| {
            if crate::app::controls::plain(ui, "Проверить вход").clicked() {
                app.accounts.codex_status = codex_status();
            }
            if crate::app::controls::plain(ui, "Войти").clicked() {
                app.accounts.codex_status = match codex_program() {
                Some(program) => match crate::app::paths::hidden_command(&program.to_string_lossy()).arg("login").spawn() {
                    Ok(_) => "Открыл вход Codex. Завершите его в браузере и нажмите «Проверить вход».".to_owned(),
                    Err(error) => format!("Не удалось открыть вход Codex: {error}"),
                },
                None => "Codex CLI не найден. Установите Codex и повторите проверку.".to_owned(),
            };
            }
        },
    );
    if !app.accounts.codex_status.is_empty() {
        ui.add_space(6.0);
        design::muted(ui, &theme, &app.accounts.codex_status);
    }
}

fn codex_program() -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(
            std::env::var_os("LOCALAPPDATA")
                .map(|root| std::path::PathBuf::from(root).join("Microsoft/WindowsApps")),
        )
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("codex.exe"))
        .find(|program| program.is_file())
        .or_else(|| {
            let output = std::process::Command::new("where.exe")
                .arg("codex.exe")
                .output()
                .ok()?;
            let path = std::path::PathBuf::from(
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .next()?
                    .trim(),
            );
            (output.status.success() && path.is_file()).then_some(path)
        })
}

fn codex_status() -> String {
    let Some(program) = codex_program() else {
        return "Codex CLI не найден. Установите Codex.".to_owned();
    };
    let output = crate::app::paths::hidden_command(&program.to_string_lossy())
        .args(["login", "status"])
        .output();
    match output {
        Ok(output) if output.status.success() => "Codex подключён к аккаунту ChatGPT.".to_owned(),
        Ok(_) => "Войдите в Codex через аккаунт ChatGPT.".to_owned(),
        Err(error) => format!("Codex не ответил: {error}"),
    }
}

fn render_page(app: &mut PolygramApp, ui: &mut Ui, page: Page) {
    let theme = app.canvas.theme;
    let mut back = crate::app::controls::plain(ui, "Назад").clicked();
    ui.add_space(12.0);
    match page {
        Page::Gemini => {
            design::section_title(ui, &theme, "Ключ Gemini");
            ui.add_space(8.0);
            GEMINI.render(ui, &theme);
            if voice::render_gemini_key(ui, &mut app.voice, &theme) {
                app.voice
                    .set_provider(ModelCapability::Text, ModelProvider::Gemini);
                back = true;
            }
        }
        Page::LiteLlm => {
            design::section_title(ui, &theme, "Сервер LiteLLM");
            ui.add_space(8.0);
            steps(ui, &theme, &[
                "Откройте адрес Вашего сервера и допишите в конце /ui.",
                "Слева выберите «Virtual Keys» и нажмите «Create New Key».",
                "Вставьте сюда адрес сервера и ключ. Серверу на этом компьютере ключ может быть не нужен.",
            ]);
            ui.add_space(12.0);
            if voice::render_litellm(ui, &mut app.voice, &theme) {
                app.voice
                    .set_provider(ModelCapability::Text, ModelProvider::LiteLlm);
                app.open_settings(Section::Poly);
                return;
            }
        }
        Page::ClaudeKey => back |= claude::render_key(app, ui),
    }
    if back {
        app.accounts.show();
        app.voice.forget_typed_keys();
        app.claude.forget_typed_secrets();
        persistence::save_now(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{drawn, test_app};

    #[test]
    fn newcomer_sees_two_steps_and_one_recommended_choice_in_each() {
        let (mut app, directory) = test_app("accounts_new");
        app.voice.forget_key();
        app.claude.executor_for_tests(false);
        let shown = drawn(&mut app, 560.0, render);
        assert!(
            shown.contains("Подключите Поли и исполнителей, и можно работать."),
            "{shown}"
        );
        assert_eq!(shown.matches("Рекомендуем").count(), 2, "{shown}");
        for text in [
            "Gemini API",
            "Claude Code",
            "Аккаунт Polygram",
            "Войти по подписке",
            "Есть ключ",
        ] {
            assert!(shown.contains(text), "{text}: {shown}");
        }
        for text in ["LiteLLM", "Модель Поли"] {
            assert!(!shown.contains(text), "лишнее спрятано: {text}");
        }
        app.accounts.other_minds = true;
        app.accounts.other_workers = true;
        let shown = drawn(&mut app, 560.0, render);
        assert!(
            shown.contains("LiteLLM") && shown.contains("Модель Поли"),
            "{shown}"
        );
        app.accounts.page = Some(Page::Gemini);
        let shown = drawn(&mut app, 560.0, render);
        assert!(
            shown.contains("Create API key")
                && shown.contains("Назад")
                && !shown.contains("Исполнители"),
            "{shown}"
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove accounts directory");
    }

    #[test]
    fn ready_accounts_do_not_ask_for_anything() {
        let (mut app, directory) = test_app("accounts_ready");
        app.voice.key_for_tests();
        app.claude.executor_for_tests(true);
        let shown = drawn(&mut app, 560.0, render);
        assert!(shown.contains("Поли и исполнители готовы."), "{shown}");
        assert!(
            shown.contains("Работает через Gemini") && !shown.contains("Рекомендуем"),
            "{shown}"
        );
        app.claude.executor_for_tests(false);
        assert!(!app.executor_ready());
        app.sidebar.poly_executes = true;
        assert!(app.executor_ready(), "модель Поли тоже исполнитель");
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove accounts directory");
    }
}

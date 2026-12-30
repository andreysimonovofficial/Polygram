//! Важный шаг агента ждёт кнопки «Разрешить», автопилот проходит его без вопроса.

use egui::Ui;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use super::{ClaudeAccess, Request};
use crate::app::controls;
use crate::app::guide;
use crate::app::sidebar::sessions::SessionStatus;
use crate::app::sidebar::state::{ChatAction, ChatActionKind, ChatWidget, Grant};
use crate::app::{design, persistence, PolygramApp};

/// Правила «разрешать подобное» общие с проверкой шага.
#[path = "../../../../mcp/src/similar.rs"]
mod similar;

const MAX_SHOWN: usize = 3_000;

/// Шаг, перед которым Claude Code остановился.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Step {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) input: JsonValue,
}

/// Остановленная работа. Она хранится вместе с сессией и переживает перезапуск.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Approval {
    step: String,
    /// Правило для подобных шагов; пусто — разрешить можно только этот.
    #[serde(default)]
    rule: String,
    /// Что это за шаг, словами для истории.
    #[serde(default)]
    what: String,
    pub(super) request: Request,
}

/// Ответ человека на остановленный шаг.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Decision {
    pub(super) step: String,
    pub(super) allow: bool,
    /// Человек ответил словами вместо кнопки.
    #[serde(default)]
    pub(super) words: String,
}

impl Approval {
    pub(crate) fn step(&self) -> &str {
        &self.step
    }

    pub(crate) fn what(&self) -> &str {
        &self.what
    }
}

impl Step {
    pub(super) fn from_json(value: &JsonValue) -> Option<Self> {
        serde_json::from_value::<Self>(value.clone())
            .ok()
            .filter(|step| !step.id.is_empty())
    }

    fn rule(&self) -> Option<String> {
        similar::rule(
            &self.name,
            self.input["command"].as_str().unwrap_or_default(),
        )
    }

    /// Что это за шаг и его точное содержание.
    fn explain(&self) -> (String, String) {
        let field = |name: &str| {
            self.input[name]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let command = field("command");
        if !command.is_empty() {
            let title = match command.to_lowercase() {
                folded if folded.contains("git") && folded.contains("push") => {
                    "Отправить изменения в общий репозиторий."
                }
                folded if folded.contains("release") => "Выпустить версию.",
                folded if folded.contains("publish") || folded.contains("deploy") => {
                    "Опубликовать в интернете."
                }
                _ => "Выполнить команду.",
            };
            (title.to_owned(), command)
        } else {
            let mut parts = self.name.trim_start_matches("mcp__").splitn(2, "__");
            let service = parts
                .next()
                .unwrap_or_default()
                .trim_start_matches("claude_ai_")
                .replace('_', " ");
            let action = parts.next().unwrap_or_default();
            // Подключения аккаунта могут называться длинным номером: человеку он ничего не говорит.
            let place = if service.len() > 30 {
                String::new()
            } else {
                format!(" в {service}")
            };
            let title = if self.name.starts_with("mcp__claude-in-chrome__") {
                "Нажать, ввести или выполнить действие на странице в Chrome.".to_owned()
            } else if action.contains("post") && action.contains("create") {
                format!("Опубликовать пост{place}.")
            } else if action.contains("send") {
                format!("Отправить сообщение{place}.")
            } else if action.contains("delete") {
                format!("Удалить{place}: {}.", action.replace('_', " "))
            } else {
                format!("Выполнить действие{place}: {}.", action.replace('_', " "))
            };
            (
                title,
                serde_json::to_string_pretty(&self.input).unwrap_or_default(),
            )
        }
    }

    /// Что произойдёт после «Разрешить», словами человека и точным содержанием.
    fn text(&self) -> String {
        let (title, details) = self.explain();
        let mut shown: String = details.chars().take(MAX_SHOWN).collect();
        if shown.len() < details.len() {
            shown.push_str("\n… показано не всё");
        }
        // Обратные кавычки внутри команды не должны закрыть блок раньше времени.
        let shown = shown.replace("```", "'''");
        format!("**Нужно Ваше разрешение**\n\n{title}\n\n```\n{shown}\n```")
    }
}

impl PolygramApp {
    /// Работа остановилась и освободила место. Продолжит её только ответ человека.
    pub(super) fn ask_person(&mut self, request: &Request, step: &Step) {
        let (target_id, session_id) = (&request.target_id, &request.chat_session);
        let button = |label: &str, allow, grant: Grant| ChatAction {
            id: format!("approval:{}:{allow}:{grant:?}", step.id),
            label: label.to_owned(),
            kind: ChatActionKind::AnswerStep {
                target_id: target_id.clone(),
                session_id: session_id.clone(),
                step: step.id.clone(),
                allow,
                grant,
            },
        };
        // Работе, начатой снаружи, постоянных разрешений не дают.
        let outside = self
            .sidebar
            .session(target_id, session_id)
            .is_some_and(|session| session.outside);
        let rule = step.rule().filter(|_| !outside).unwrap_or_default();
        let mut actions = vec![button("Разрешить", true, Grant::Once)];
        if !rule.is_empty() {
            actions.push(button(
                &format!("Разрешать подобное: {}", similar::title(&rule)),
                true,
                Grant::Similar,
            ));
        }
        if !outside {
            actions.push(button("Разрешать всё", true, Grant::All));
        }
        actions.push(button("Отклонить", false, Grant::Once));
        let widgets = vec![ChatWidget::Actions { actions }];
        let approval = Approval {
            step: step.id.clone(),
            rule,
            what: step.explain().0,
            request: Request {
                decision: None,
                again: false,
                started: false,
                ..request.clone()
            },
        };
        self.sidebar
            .set_approval(target_id, session_id, Some(approval));
        self.sidebar
            .close_cycle(target_id, session_id, &request.request_id);
        self.sidebar.complete_session(
            target_id,
            session_id,
            step.text(),
            step_event(&step.id),
            widgets,
            SessionStatus::AwaitingHuman,
        );
        persistence::save_now(self);
    }

    /// Кнопка под вопросом. Старая кнопка второй раз ничего не разрешает.
    pub(crate) fn answer_step(
        &mut self,
        target_id: &str,
        session_id: &str,
        step: &str,
        allow: bool,
        grant: Grant,
    ) -> Result<(), String> {
        let asked = self
            .sidebar
            .session(target_id, session_id)
            .and_then(|session| session.approval.as_deref());
        let Some(asked) = asked.filter(|approval| approval.step == step) else {
            return Err("На этот вопрос уже ответили.".to_owned());
        };
        match grant {
            Grant::Similar if allow && !asked.rule.is_empty() => {
                let rule = asked.rule.clone();
                let mut config = self.sidebar.node_config(target_id);
                if !config.claude.allowed.contains(&rule) {
                    config.claude.allowed.push(rule);
                    self.sidebar.set_node_config(target_id, config);
                }
            }
            // «Всё» — это автопилот: его включает отдельное окно, и шаг ждёт ответа в нём.
            Grant::All if allow && !self.sidebar.node_config(target_id).claude.autopilot => {
                self.claude.ask_autopilot = Some(target_id.to_owned());
                self.claude.autopilot_step = Some((session_id.to_owned(), step.to_owned()));
                return Ok(());
            }
            _ => {}
        }
        let decision = Decision {
            step: step.to_owned(),
            allow,
            words: String::new(),
        };
        let what = self
            .sidebar
            .session(target_id, session_id)
            .and_then(|session| session.approval.as_ref())
            .map(|asked| asked.what.clone())
            .unwrap_or_default();
        if let Some(request) = self.decide(target_id, session_id, decision) {
            let answer = if allow {
                "Разрешён шаг"
            } else {
                "Отклонён шаг"
            };
            self.note_user(format!("{answer}: {what}"), target_id);
            self.sidebar
                .resume_session(target_id, session_id, &request.request_id);
            self.claude.queue.push_front(request);
        }
        Ok(())
    }

    /// Забирает остановленную работу вместе с ответом человека.
    fn decide(&mut self, target_id: &str, session_id: &str, decision: Decision) -> Option<Request> {
        let approval = self.sidebar.set_approval(target_id, session_id, None)?;
        let answer = if decision.allow {
            "Разрешено"
        } else {
            "Отклонено"
        };
        self.sidebar
            .answer_widgets(target_id, &step_event(&approval.step), answer);
        let link = self.sidebar.node_config(target_id).claude;
        let outside = self
            .sidebar
            .session(target_id, session_id)
            .is_some_and(|session| session.outside);
        let allowed = if outside { Vec::new() } else { link.allowed };
        Some(Request {
            decision: Some(decision),
            allowed,
            autopilot: link.autopilot && !outside,
            ..approval.request
        })
    }

    /// Работу остановили: её вопрос снимается с отказом.
    pub(crate) fn refuse_step(&mut self, target_id: &str, session_id: &str) {
        self.decide(target_id, session_id, Decision::default());
    }

    /// Человек написал словами вместо кнопки: шаг не выполняется, а агент получает его слова.
    pub(super) fn answer_with_words(
        &mut self,
        target_id: &str,
        session_id: &str,
        words: &str,
    ) -> Option<Decision> {
        let step = self
            .sidebar
            .session(target_id, session_id)?
            .approval
            .as_ref()?
            .step
            .clone();
        let decision = Decision {
            step,
            allow: false,
            words: words.to_owned(),
        };
        self.decide(target_id, session_id, decision)?.decision
    }
}

pub(super) fn step_event(step: &str) -> String {
    format!("{ASKED}{step}")
}

/// Так начинается `event_id` вопроса: Claude Code знает свой вопрос и сам.
pub(crate) const ASKED: &str = "approval:";

/// Что разрешено агенту и автопилот. Включить его может только человек в этом окне.
pub(super) fn render_access(
    ui: &mut Ui,
    app: &mut PolygramApp,
    target_id: &str,
    link: &mut super::ClaudeLink,
) {
    let theme = app.canvas.theme;
    let super::ClaudeLink {
        access,
        autopilot,
        allowed,
        ..
    } = link;
    design::muted(ui, &theme, "Что разрешено");
    let levels = ui.add_enabled_ui(!*autopilot, |ui| {
        for level in ClaudeAccess::ALL {
            if controls::radio(ui, *access == level, level.title()) {
                *access = level;
            }
        }
    });
    guide::mark_response(ui, "setting:access", &levels.response);
    design::muted(ui, &theme, "С «Только читать» агент не меняет ни файлы, ни карту. Публикации, отправка наружу и другие важные шаги ждут кнопки «Разрешить» в чате.");
    if !allowed.is_empty() {
        ui.add_space(8.0);
        design::muted(ui, &theme, "Разрешено без вопросов");
        allowed.retain(|rule| {
            ui.horizontal(|ui| {
                ui.label(similar::title(rule));
                !controls::low_button(ui, "Спрашивать снова")
            })
            .inner
        });
    }
    ui.add_space(8.0);
    design::muted(ui, &theme, "Автопилот");
    let mut on = *autopilot;
    let choice = controls::checkbox(ui, &mut on, "Полный доступ без вопросов");
    guide::mark_response(ui, "setting:autopilot", &choice);
    if choice.changed() {
        if on {
            app.claude.ask_autopilot(target_id);
        } else {
            *autopilot = false;
        }
    }
    design::muted(ui, &theme, "Важные шаги не ждут кнопки «Разрешить». Включить автопилот можете только Вы, агенты этого сделать не могут.");
}

pub(crate) fn render_autopilot(app: &mut PolygramApp, ctx: &egui::Context) {
    let theme = app.canvas.theme;
    let Some(target_id) = app.claude.ask_autopilot.clone() else {
        return;
    };
    let poly = target_id == crate::app::sidebar::model::AGENT_ROOT_ID;
    let name = app.person_name(&target_id);
    let Some(name) = name else {
        app.claude.ask_autopilot = None;
        return;
    };
    let mut answer = None;
    let modal = egui::Modal::new(egui::Id::new("claude_autopilot"))
        .backdrop_color(egui::Color32::from_black_alpha(polygram_canvas::modal::MODAL_OVERLAY_ALPHA))
        .frame(design::window_frame(&theme))
        .show(ctx, |ui| {
            ui.set_width(440.0);
            egui::Frame::new().inner_margin(egui::Margin::same(24)).show(ui, |ui| {
                design::window_title(ui, &theme, format!("Автопилот: {name}"));
                ui.add_space(12.0);
                let text = if poly {
                    "На автопилоте Поли сама принимает результаты и итоги совещаний всей компании. Вы видите их в «Истории», \
                     но Вашего ответа они не ждут."
                } else {
                    "На автопилоте агент без вопросов публикует посты, отправляет изменения и выполняет любые команды. \
                            Отменить уже сделанное получится не всегда. Результаты и итоги внутри отдела он тоже принимает сам."
                };
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(8.0);
                if !poly {
                    design::muted(ui, &theme, "Важные шаги других отделов и процессов по-прежнему ждут «Разрешить».");
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if crate::app::controls::main(ui, "Включить автопилот").clicked() {
                        answer = Some(true);
                    }
                    if crate::app::controls::plain(ui, "Отмена").clicked() {
                        answer = Some(false);
                    }
                });
            });
        });
    if modal.should_close() {
        answer = Some(false);
    }
    if let Some(on) = answer {
        app.claude.ask_autopilot = None;
        let step = app.claude.autopilot_step.take();
        if on {
            app.set_autopilot(&target_id, true);
            if let Some((session, step)) = step {
                // На вопрос могли ответить, пока окно было открыто.
                let _ = app.answer_step(&target_id, &session, &step, true, Grant::Once);
            }
        }
    }
}

impl super::ClaudeState {
    /// Окно с вопросом: само включение ждёт ответа человека в нём.
    pub(crate) fn ask_autopilot(&mut self, target_id: &str) {
        self.ask_autopilot = Some(target_id.to_owned());
        self.autopilot_step = None;
    }
}

impl PolygramApp {
    pub(crate) fn set_autopilot(&mut self, target_id: &str, on: bool) {
        let mut config = self.sidebar.node_config(target_id);
        config.claude.autopilot = on;
        self.sidebar.set_node_config(target_id, config);
        self.note_user(
            format!(
                "Автопилот {}",
                if on {
                    "включён"
                } else {
                    "выключен"
                }
            ),
            target_id,
        );
        if on {
            self.accept_waiting();
        }
        persistence::save_now(self);
    }
}

//! Поли помогает освоиться: подсвечивает нужную кнопку и меняет настройки по просьбе.
//!
//! Подсветка сама ничего не нажимает. Текущий шаг не хранится: это последний шаг показа,
//! чья кнопка сейчас видна. Поэтому показ не сбивается, если человек прошёл часть пути сам.
//! Решение описано в `docs/DECISIONS/ADR-028-poly-guide.md`.

mod answers;
mod change;
pub(crate) mod chips;
mod marks;
mod overlay;
mod steps;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use polygram_core::NodeKind;
use serde::{Deserialize, Serialize};

pub(crate) use change::{color, Change, Setting, Stage};
pub(crate) use marks::{mark, mark_response};

use crate::app::settings_window::Section;
use crate::app::sidebar::model::{ancestor_ids, AGENT_ROOT_ID};
use crate::app::sidebar::state::{ChatAction, ChatActionKind, ChatWidget};
use crate::app::PolygramApp;

/// Так начинаются `event_id` слов, которые сказала не модель, а сама программа.
pub(crate) const SAID: &str = "guide";
pub(super) const STOPPED: &str = "Хорошо, показ закончен. Спросите ещё раз, когда понадобится.";

/// Что показать.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Подключить Поли и исполнителей.
    Start,
    CreateProcess,
    Backups,
    Autopilot {
        node: String,
    },
    Access {
        node: String,
    },
    /// Поле, куда вставляют ключ.
    Key {
        claude: bool,
    },
    Devices,
    Setting {
        setting: Setting,
        node: String,
    },
}

/// Кнопка в ответе Поли.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    Show(Place),
    /// Сразу открыть нужное окно, без пути к нему.
    Open(Place),
    Change {
        setting: Setting,
        node: String,
        value: String,
    },
    /// Человек нажал готовый вопрос.
    Question(String),
    Nothing(String),
}

struct Show {
    place: Place,
    /// Поли была подключена до показа: её шага в счёте нет.
    had_poly: bool,
    /// Что стояло на карте: по новому Процессу видно, что показ удался.
    objects: BTreeSet<String>,
    /// С какого времени ни одной нужной кнопки не видно.
    missing: Option<f64>,
    /// Нажатие мимо: время и шаг, который был на экране.
    missed: Option<(f64, usize)>,
    wrong_button: bool,
    stopped: bool,
}

#[derive(Default)]
pub(crate) struct Guide {
    show: Option<Show>,
    /// Открывается ли Polygram вместе с Windows: спрашивать её на каждом кадре дорого.
    autostart: Option<bool>,
}

impl Guide {
    #[cfg(test)]
    pub(crate) fn showing(&self) -> bool {
        self.show.is_some()
    }
}

fn reply(label: &str, ask: Ask) -> ChatAction {
    ChatAction {
        id: format!("{SAID}:{label}"),
        label: label.to_owned(),
        kind: ChatActionKind::Guide(ask),
    }
}

fn replies(actions: Vec<ChatAction>) -> Vec<ChatWidget> {
    vec![ChatWidget::Actions { actions }]
}

impl Place {
    /// Место по имени, которым его называет Поли.
    fn from_code(code: &str, node: &str) -> Result<Self, String> {
        let node = node.to_owned();
        Ok(match code {
            "start" | "accounts" => Self::Start,
            "create_process" => Self::CreateProcess,
            "backups" => Self::Backups,
            "autopilot" => Self::Autopilot { node },
            "access" => Self::Access { node },
            "key" => Self::Key { claude: false },
            "devices" => Self::Devices,
            other => Self::Setting {
                setting: Setting::from_code(other)?,
                node,
            },
        })
    }

    /// Отдел или Процесс, чьи настройки нужны.
    fn node(&self) -> Option<&str> {
        match self {
            Self::Autopilot { node } | Self::Access { node } => Some(node),
            Self::Setting { setting, node } if setting.in_node_window(node) => Some(node),
            _ => None,
        }
    }

    fn section(&self) -> Option<Section> {
        Some(match self {
            Self::Start | Self::Key { .. } => Section::Accounts,
            Self::Backups => Section::Backups,
            Self::Devices => Section::Devices,
            Self::Autopilot { node } if node == AGENT_ROOT_ID => Section::Poly,
            Self::Setting { setting, node } if !setting.in_node_window(node) => {
                setting.section()?
            }
            _ => return None,
        })
    }
}

impl PolygramApp {
    fn first_department(&self) -> Option<(String, String)> {
        let departments = || {
            self.canvas
                .objects
                .iter()
                .filter(|object| object.kind == NodeKind::Department)
        };
        let first = departments()
            .find(|object| object.parent.is_none())
            .or_else(|| departments().next())?;
        Some((first.id.clone(), first.name.clone()))
    }

    /// Начинает показ с того места, где человек сейчас.
    pub(crate) fn begin_show(&mut self, place: Place) -> Result<(), String> {
        if let Some(node) = place.node().filter(|node| *node != AGENT_ROOT_ID) {
            if !self.canvas.objects.iter().any(|object| object.id == node) {
                return Err("этого отдела или процесса на карте нет".to_owned());
            }
            self.sidebar
                .expanded
                .extend(ancestor_ids(&self.canvas.objects, node));
        }
        if let Place::Setting { setting, node } = &place {
            let (setting, node) = (*setting, node.clone());
            self.setting(setting, &node)?;
        }
        // Окно инструментов открывается сразу: путь к нему лежит через скрепку того же чата.
        if let Place::Setting {
            setting: Setting::Tools,
            node,
        } = &place
        {
            self.sidebar.attach = Some(crate::app::sidebar::Attach::Tools(
                crate::app::claude::ToolsView::of(node),
            ));
            return Ok(());
        }
        self.sidebar.full = false;
        self.sidebar.tree_hidden = false;
        self.sidebar.query.clear();
        if self.sidebar.selected_tree.as_deref() != Some(AGENT_ROOT_ID) {
            self.select_node(AGENT_ROOT_ID);
        }
        self.reveal_chat();
        match &place {
            Place::CreateProcess => {
                if let Some((id, _)) = self.first_department() {
                    self.focus_object(id);
                }
            }
            // Путь к полю ключа человеку не нужен: поле открывается сразу.
            Place::Key { claude } => {
                self.open_settings(Section::Accounts);
                self.accounts.page = Some(if *claude {
                    crate::app::accounts::Page::ClaudeKey
                } else {
                    crate::app::accounts::Page::Gemini
                });
            }
            _ => {}
        }
        self.guide.show = Some(Show {
            place,
            had_poly: self.poly_thinks(),
            objects: self
                .canvas
                .objects
                .iter()
                .map(|object| object.id.clone())
                .collect(),
            missing: None,
            missed: None,
            wrong_button: false,
            stopped: false,
        });
        Ok(())
    }

    /// Сведения для чата Поли: готовые вопросы и карточки, которые уже не вернуть.
    pub(crate) fn refresh_guide(&mut self) {
        self.sidebar.guide_questions = self.guide_questions();
        self.refresh_changes();
    }

    /// Автозапуск поменяли в настройках: спросить Windows заново.
    pub(crate) fn forget_autostart(&mut self) {
        self.guide.autostart = None;
    }

    pub(super) fn stop_show(&mut self) {
        self.guide.show = None;
        self.say(STOPPED, Vec::new());
    }

    /// Поли чем думать: ключ, свой сервер или Claude Code.
    pub(super) fn poly_thinks(&self) -> bool {
        self.voice.poly_mind().is_some() || self.sidebar.node_config(AGENT_ROOT_ID).claude.enabled
    }

    pub(crate) fn guide_action(&mut self, ask: Ask) -> Result<(), String> {
        match ask {
            Ask::Show(place) => self.begin_show(place),
            Ask::Open(place) => {
                let section = place.section();
                self.begin_show(place)?;
                if let Some(section) = section {
                    self.open_settings(section);
                }
                Ok(())
            }
            Ask::Change {
                setting,
                node,
                value,
            } => {
                let change = self.propose_change(setting, &node, &value)?;
                self.tell_change(setting, &node, change);
                Ok(())
            }
            Ask::Question(text) => {
                self.ask_poly(text);
                Ok(())
            }
            Ask::Nothing(words) => {
                self.say(&words, Vec::new());
                Ok(())
            }
        }
    }

    /// Команда Поли: подсветить место в программе.
    pub(crate) fn show_by_poly(
        &mut self,
        code: &str,
        node: &str,
    ) -> Result<serde_json::Value, String> {
        self.begin_show(Place::from_code(code, node)?)?;
        Ok(
            serde_json::json!({ "shown": true, "message": "Нужная кнопка подсвечена. Нажимает её человек." }),
        )
    }
}

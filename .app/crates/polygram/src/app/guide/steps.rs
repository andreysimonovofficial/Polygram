//! Путь к каждому месту: какие кнопки нажать и что сказать у каждой.

use polygram_core::NodeKind;

use super::{Place, Setting, Show};
use crate::app::settings_window::Section;
use crate::app::sidebar::model::{AGENT_ROOT_ID, USER_ROOT_ID};
use crate::app::PolygramApp;

pub(super) struct Step {
    pub(super) mark: String,
    pub(super) text: String,
    /// Помощь по дороге: в счёт шагов не входит.
    pub(super) aside: bool,
    /// Нажимать не нужно, человек читает и отвечает «Понятно».
    pub(super) reading: bool,
    /// Не время: предыдущее ещё не сделано или уже не нужно.
    pub(super) waits: bool,
}

fn press(mark: impl Into<String>, text: impl Into<String>) -> Step {
    Step {
        mark: mark.into(),
        text: text.into(),
        aside: false,
        reading: false,
        waits: false,
    }
}

fn read(mark: &str, text: impl Into<String>) -> Step {
    Step {
        reading: true,
        ..press(mark, text)
    }
}

pub(super) const CANVAS: &str = "map";
pub(super) const PROCESS_MENU: &str = "menu:Настроить иконку";
const MENU_CREATE: &str = "menu:Создать Процесс в отделе";

impl Setting {
    /// Настройка узла лежит в его собственном окне, общая — в разделе настроек.
    pub(super) fn in_node_window(self, node: &str) -> bool {
        match self {
            Self::NodeVoice | Self::AcceptsCalls | Self::Executor | Self::UserName => true,
            Self::Model => !matches!(
                node,
                "" | "text"
                    | "image"
                    | "video"
                    | "voice"
                    | "departments"
                    | "processes"
                    | AGENT_ROOT_ID
            ),
            _ => false,
        }
    }

    pub(super) fn section(self) -> Option<Section> {
        Some(match self {
            Self::MapBackground | Self::OldLines => Section::Map,
            Self::CallKey | Self::VoiceMode | Self::Model => Section::Poly,
            Self::Autostart | Self::AutoUpdate => Section::Program,
            Self::Workplace => Section::Devices,
            Self::InternetBackups => Section::Backups,
            _ => return None,
        })
    }

    pub(super) fn mark(self) -> &'static str {
        match self {
            Self::MapBackground => "setting:background",
            Self::OldLines => "setting:lines",
            Self::CallKey => "setting:call_key",
            Self::NodeVoice => "setting:voice",
            Self::AcceptsCalls => "setting:calls",
            Self::UserName => "setting:name",
            Self::Autostart => "setting:autostart",
            Self::AutoUpdate => "setting:update",
            Self::Model => "setting:model",
            Self::VoiceMode => "setting:voice_mode",
            Self::Executor => "setting:executor",
            Self::Workplace => "setting:workplace",
            Self::InternetBackups => "setting:internet_backups",
            Self::Tools => "setting:tools",
        }
    }

    fn here(self) -> &'static str {
        match self {
            Self::MapBackground => "Цвет фона меняется здесь.",
            Self::OldLines => "Построение линий меняется здесь.",
            Self::CallKey => "Клавиша звонка меняется здесь.",
            Self::NodeVoice => "Голос выбирается здесь.",
            Self::AcceptsCalls => "Приём звонков включается здесь.",
            Self::UserName => "Ваше имя меняется здесь.",
            Self::Autostart => "Запуск вместе с Windows включается здесь.",
            Self::AutoUpdate => "Автоматическое обновление включается здесь.",
            Self::Model => "Модель выбирается здесь.",
            Self::VoiceMode => "Режим разговора выбирается здесь.",
            Self::Executor => "Кто отвечает, выбирается здесь.",
            Self::Workplace => "Где работают агенты, выбирается здесь.",
            Self::InternetBackups => "Копии в интернете включаются здесь.",
            Self::Tools => "Инструменты выбираются здесь.",
        }
    }
}

impl PolygramApp {
    pub(super) fn show_steps(&self, show: &Show) -> Vec<Step> {
        let place = &show.place;
        if let Place::CreateProcess = place {
            return self.process_steps(show);
        }
        if let Place::Key { .. } = place {
            return vec![read(
                "key:field",
                "Ключ вставляют здесь. Нажмите «Подключить».",
            )];
        }
        let mut steps = Vec::new();
        if let Some(section) = place.section() {
            let back = press(
                format!("row:{AGENT_ROOT_ID}"),
                "Вернитесь ко Мне: нажмите «Поли» в списке слева.",
            );
            steps.push(Step {
                aside: true,
                ..back
            });
            steps.push(press(
                format!("gear:{AGENT_ROOT_ID}"),
                "Нажмите шестерёнку. Откроются настройки.",
            ));
            steps.push(press(
                format!("section:{}", section.title()),
                format!("Нажмите «{}».", section.title()),
            ));
        } else {
            let node = match place {
                Place::Setting {
                    setting: Setting::UserName,
                    ..
                } => USER_ROOT_ID,
                _ => place.node().unwrap_or_default(),
            };
            let object = self.canvas.objects.iter().find(|object| object.id == node);
            let process = object.is_some_and(|object| object.kind == NodeKind::Process);
            let (what, whose) = match object {
                Some(object) if process => (format!("процесс «{}»", object.name), "процесса"),
                Some(object) => (format!("отдел «{}»", object.name), "отдела"),
                None => ("на своё имя".to_owned(), "имени"),
            };
            steps.push(press(
                format!("row:{node}"),
                format!("Нажмите {what} в списке слева."),
            ));
            steps.push(press(
                format!("gear:{node}"),
                format!("Нажмите шестерёнку. Откроются настройки {whose}."),
            ));
        }
        match place {
            Place::Start => {
                let ready = self.poly_thinks();
                if !show.had_poly {
                    let text = "Нажмите «Подключить». Так Я смогу отвечать на любые вопросы.";
                    steps.push(Step {
                        waits: ready,
                        ..press("connect:poly", text)
                    });
                }
                let button = if self.claude.connect_missing() {
                    "Установить и войти"
                } else {
                    "Войти по подписке"
                };
                let text = format!("Теперь исполнители. Нажмите «{button}».");
                steps.push(Step {
                    waits: !ready,
                    ..press("connect:workers", text)
                });
            }
            Place::Backups => steps.push(read(
                "backups",
                "Здесь все копии карты. «Восстановить» вернёт карту из выбранной копии.",
            )),
            Place::Devices => steps.push(read(
                "devices",
                "Здесь Ваши компьютеры. Какой из них сервер, решаете Вы.",
            )),
            Place::Autopilot { node } | Place::Access { node } => {
                let config = self.sidebar.node_config(node).claude;
                if node != AGENT_ROOT_ID && !config.enabled {
                    steps.push(read("setting:claude", "Сначала включите «Отвечает Claude Code»: автопилот и доступ есть только у него."));
                } else if let Place::Access { .. } = place {
                    steps.push(read(
                        "setting:access",
                        "Что разрешено агенту, выбираете Вы здесь.",
                    ));
                } else {
                    steps.push(read(
                        "setting:autopilot",
                        "Автопилот здесь. Включать или нет, решаете Вы.",
                    ));
                }
            }
            Place::Setting { setting, .. } => steps.push(read(setting.mark(), setting.here())),
            Place::CreateProcess | Place::Key { .. } => {}
        }
        steps
    }

    fn process_steps(&self, show: &Show) -> Vec<Step> {
        if self.first_department().is_none() {
            return vec![
                press(
                    CANVAS,
                    "Нажмите правой кнопкой мыши на свободном месте карты.",
                ),
                press("menu:Создать", "Выберите «Создать»."),
                press("menu:Процесс", "Выберите «Процесс»."),
            ];
        }
        let other = self.menu.position.is_some()
            && self.menu.object.as_ref().is_some_and(|id| {
                self.canvas
                    .objects
                    .iter()
                    .any(|object| object.id == *id && object.kind == NodeKind::Process)
            });
        let text = if other {
            "Открылось меню процесса. Нажмите правой кнопкой мыши на свободном месте отдела."
        } else if show.wrong_button {
            "Сейчас была левая кнопка мыши. Нажмите на отделе правой."
        } else {
            "Нажмите правой кнопкой мыши на свободном месте отдела."
        };
        vec![
            press(CANVAS, text),
            press(MENU_CREATE, "Выберите «Создать Процесс в отделе»."),
        ]
    }
}

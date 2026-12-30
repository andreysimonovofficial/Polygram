//! Настройки, которые Поли меняет по просьбе.

use super::*;

/// Всё, что Поли может поменять по просьбе. Чего здесь нет, меняет только человек.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    MapBackground,
    OldLines,
    CallKey,
    NodeVoice,
    AcceptsCalls,
    UserName,
    Autostart,
    AutoUpdate,
    Model,
    VoiceMode,
    Executor,
    Workplace,
    InternetBackups,
    /// Плагины и навыки узла.
    Tools,
}

impl Setting {
    pub(crate) fn from_code(code: &str) -> Result<Self, String> {
        serde_json::from_value(code.into()).map_err(|_| format!("Неизвестная настройка: {code}"))
    }

    /// Влияет на расходы, компьютер или исполнителя: сначала человек нажимает «Да».
    pub(super) fn asks_first(self) -> bool {
        !matches!(
            self,
            Self::MapBackground
                | Self::OldLines
                | Self::CallKey
                | Self::NodeVoice
                | Self::AcceptsCalls
                | Self::UserName
        )
    }

    pub(super) fn of_node(self) -> bool {
        matches!(self, Self::NodeVoice | Self::AcceptsCalls | Self::Executor)
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::MapBackground => "Цвет фона карты",
            Self::OldLines => "Построение линий связи",
            Self::CallKey => "Клавиша быстрого звонка",
            Self::NodeVoice => "Голос",
            Self::AcceptsCalls => "Приём звонков",
            Self::UserName => "Ваше имя",
            Self::Autostart => "Открывать вместе с Windows",
            Self::AutoUpdate => "Обновлять автоматически",
            Self::Model => "Модель",
            Self::VoiceMode => "Режим голосового разговора",
            Self::Executor => "Кто отвечает",
            Self::Workplace => "Где работают агенты",
            Self::InternetBackups => "Копии карты в интернете",
            Self::Tools => "Инструменты",
        }
    }
}

pub(super) fn switch(value: &str) -> Result<bool, String> {
    match value.trim() {
        ON => Ok(true),
        OFF => Ok(false),
        other => Err(format!("Нужно on или off, а не «{other}».")),
    }
}

pub(super) fn code(on: bool) -> String {
    if on { ON } else { OFF }.to_owned()
}

/// «#1a1a1a» → цвет.
pub(crate) fn color(value: &str) -> Option<[u8; 3]> {
    let digits = value
        .trim()
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.is_ascii())?;
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

pub(super) fn hotkey(value: &str) -> Result<Hotkey, String> {
    let json = match value.trim() {
        OFF => return Ok(Hotkey::Off),
        double @ ("ctrl" | "alt" | "shift" | "win") => format!(r#"{{"double":"{double}"}}"#),
        saved => saved.to_owned(),
    };
    serde_json::from_str(&json).map_err(|_| "Клавиша: ctrl, alt, shift или win (двойное нажатие) либо off. Сочетание человек выбирает сам в настройках.".to_owned())
}

/// Чья это модель: способность Поли, все Отделы, все Процессы или один узел.
pub(super) fn capability(node: &str) -> Option<(ModelCapability, &'static str)> {
    match node {
        "" | "text" | AGENT_ROOT_ID => Some((ModelCapability::Text, "Модель Поли")),
        "image" => Some((ModelCapability::Image, "Модель для картинок")),
        "video" => Some((ModelCapability::Video, "Модель для видео")),
        "voice" => Some((ModelCapability::Voice, "Модель для голоса")),
        _ => None,
    }
}

pub(super) fn node_type(node: &str) -> Option<(SidebarTargetKind, &'static str)> {
    match node {
        "departments" => Some((SidebarTargetKind::Department, "Модель всех отделов")),
        "processes" => Some((SidebarTargetKind::Process, "Модель всех процессов")),
        _ => None,
    }
}

pub(super) fn split_model(value: &str) -> Option<(ModelProvider, &str)> {
    let known = [
        ("gemini:", ModelProvider::Gemini),
        ("litellm:", ModelProvider::LiteLlm),
    ];
    known
        .into_iter()
        .find_map(|(prefix, provider)| Some((provider, value.trim().strip_prefix(prefix)?)))
}

impl PolygramApp {
    pub(in super::super) fn setting(
        &mut self,
        setting: Setting,
        node: &str,
    ) -> Result<String, String> {
        if setting.of_node() && !self.canvas.objects.iter().any(|object| object.id == node) {
            return Err("Отдел или Процесс не найден. Возьмите object_id из карты.".to_owned());
        }
        let config = self.sidebar.node_config(node);
        Ok(match setting {
            Setting::MapBackground => self
                .canvas
                .background()
                .map_or(String::new(), |[red, green, blue]| {
                    format!("#{red:02x}{green:02x}{blue:02x}")
                }),
            Setting::OldLines => code(self.canvas.old_lines()),
            Setting::CallKey => serde_json::to_string(&self.voice.quick.hotkey)
                .map_err(|error| error.to_string())?,
            Setting::NodeVoice => config.voice,
            Setting::AcceptsCalls => code(!config.calls_off),
            Setting::UserName => self.sidebar.user_name.clone(),
            Setting::Autostart => {
                if !autostart::available() {
                    return Err("Это работает только в установленном Polygram.".to_owned());
                }
                // Спрашивать Windows на каждом кадре дорого.
                code(*self.guide.autostart.get_or_insert_with(autostart::enabled))
            }
            Setting::AutoUpdate => {
                if !self.updates.enabled {
                    return Err("Это работает только в установленном Polygram.".to_owned());
                }
                code(self.updates.settings.automatic)
            }
            Setting::Model => {
                if let Some((capability, _)) = capability(node) {
                    let provider = if self.voice.provider(capability) == ModelProvider::Gemini {
                        "gemini"
                    } else {
                        "litellm"
                    };
                    format!("{provider}:{}", self.voice.selected_model(capability))
                } else if let Some((kind, _)) = node_type(node) {
                    self.voice.node_type_model(kind).to_owned()
                } else if self.canvas.objects.iter().any(|object| object.id == node) {
                    config.model
                } else {
                    return Err("Чья модель: text, image, video, voice, departments, processes или ID узла с карты.".to_owned());
                }
            }
            Setting::VoiceMode => if self.voice.mode() == VoiceMode::Local {
                "local"
            } else {
                "gemini"
            }
            .to_owned(),
            Setting::Executor => match config.entity {
                NodeEntityKind::Me => "me",
                NodeEntityKind::Human => "human",
                NodeEntityKind::Department => "department",
                NodeEntityKind::Agent
                    if config.claude.enabled
                        && config.claude.executor == crate::app::claude::Executor::Codex =>
                {
                    "codex"
                }
                NodeEntityKind::Agent if config.claude.enabled => "claude",
                NodeEntityKind::Agent => "agent",
            }
            .to_owned(),
            Setting::Workplace => if self.claude.works_on_server() {
                "server"
            } else {
                "here"
            }
            .to_owned(),
            Setting::InternetBackups => {
                if !self.claude.signed_in() {
                    return Err(
                        "Сначала человек входит в аккаунт Polygram: настройки, «Аккаунты»."
                            .to_owned(),
                    );
                }
                code(self.sidebar.internet_backups)
            }
            Setting::Tools => {
                serde_json::to_string(&self.toolset(node)).map_err(|error| error.to_string())?
            }
        })
    }

    /// Приводит просьбу к значению настройки, ничего не меняя.
    pub(super) fn wanted(
        &self,
        setting: Setting,
        node: &str,
        value: &str,
    ) -> Result<String, String> {
        let value = value.trim();
        Ok(match setting {
            Setting::MapBackground if value.is_empty() || value == "default" => String::new(),
            // Модель не знает, какой фон сейчас, поэтому оттенок считает приложение.
            Setting::MapBackground if matches!(value, "lighter" | "darker") => {
                let shade = |part: u8| if value == "lighter" { part.saturating_add(20) } else { part.saturating_sub(20) };
                let [red, green, blue, _] = self.canvas.theme.bg.to_array().map(shade);
                format!("#{red:02x}{green:02x}{blue:02x}")
            }
            Setting::MapBackground => {
                color(value).ok_or("Цвет нужен в виде #1a1a1a, светлее — lighter, темнее — darker, обычный фон — default.")?;
                value.to_lowercase()
            }
            Setting::CallKey => serde_json::to_string(&hotkey(value)?).map_err(|error| error.to_string())?,
            Setting::NodeVoice if value.is_empty() => String::new(),
            Setting::NodeVoice => voices::find(value).ok_or_else(|| format!("Такого голоса нет. Есть: {}.", voices::list()))?.to_owned(),
            Setting::UserName => value.chars().take(60).collect(),
            Setting::Model => {
                let named = value.is_empty() || split_model(value).is_some_and(|(_, model)| !model.trim().is_empty());
                if !named || value.is_empty() && capability(node).is_some() {
                    return Err("Модель нужна в виде gemini:название или litellm:название.".to_owned());
                }
                value.to_owned()
            }
            Setting::VoiceMode if matches!(value, "local" | "gemini") => value.to_owned(),
            Setting::VoiceMode => return Err("Режим разговора: gemini или local.".to_owned()),
            Setting::Executor if value == "department" => {
                self.check_executor(node, NodeEntityKind::Department)?;
                value.to_owned()
            }
            Setting::Executor if matches!(value, "me" | "human" | "agent" | "claude" | "codex") => value.to_owned(),
            Setting::Executor => return Err("Кто отвечает: me, human, agent, claude, codex или department (отдел, в котором лежит процесс).".to_owned()),
            Setting::Workplace if value == "here" => value.to_owned(),
            Setting::Workplace if value == "server" => {
                self.claude.first_server().ok_or("Ни один компьютер не отмечен сервером. Это делает человек: настройки, «Устройства».")?;
                value.to_owned()
            }
            Setting::Workplace => return Err("Место работы: here или server.".to_owned()),
            Setting::Tools => {
                let set: Toolset = serde_json::from_str(value).map_err(|_| "Набор инструментов предлагает offer_tools.".to_owned())?;
                serde_json::to_string(&set).map_err(|error| error.to_string())?
            }
            _ => code(switch(value)?),
        })
    }

    /// Значение словами человека.
    pub(super) fn setting_words(&self, setting: Setting, value: &str) -> String {
        match setting {
            Setting::MapBackground => match value {
                "" => "обычный",
                LIGHTER => "светлее",
                other => other,
            }
            .to_owned(),
            Setting::OldLines => if value == ON {
                "старое"
            } else {
                "новое"
            }
            .to_owned(),
            Setting::CallKey => {
                hotkey(value).map_or_else(|_| value.to_owned(), |hotkey| hotkey.title())
            }
            Setting::NodeVoice if value.is_empty() => "подберётся при первом звонке".to_owned(),
            Setting::NodeVoice => voices::title(value).to_owned(),
            Setting::UserName => if value.is_empty() { "Я" } else { value }.to_owned(),
            Setting::Model if value.is_empty() => "как у приложения".to_owned(),
            Setting::Model => split_model(value).map_or_else(
                || value.to_owned(),
                |(provider, model)| {
                    format!(
                        "{}, {}",
                        if provider == ModelProvider::Gemini {
                            "Gemini"
                        } else {
                            "LiteLLM"
                        },
                        if model.is_empty() {
                            "не выбрана"
                        } else {
                            model
                        }
                    )
                },
            ),
            Setting::VoiceMode => if value == "local" {
                VoiceMode::Local
            } else {
                VoiceMode::GeminiLive
            }
            .title()
            .to_owned(),
            Setting::Executor => match value {
                "me" => "Вы",
                "human" => "другой человек",
                "department" => "отдел, в котором лежит процесс",
                "claude" => "Claude Code",
                "codex" => "Codex",
                _ => "агент для разговора",
            }
            .to_owned(),
            Setting::Tools => serde_json::from_str(value)
                .map_or_else(|_| "ничего".to_owned(), |set| self.toolset_words(&set)),
            Setting::Workplace if value == "here" => "на этом компьютере".to_owned(),
            Setting::Workplace => self.claude.first_server().map_or_else(
                || "на сервере".to_owned(),
                |name| format!("на сервере {name}"),
            ),
            _ => if value == ON {
                "включено"
            } else {
                "выключено"
            }
            .to_owned(),
        }
    }

    pub(super) fn write_setting(
        &mut self,
        setting: Setting,
        node: &str,
        value: &str,
    ) -> Result<(), String> {
        self.setting(setting, node)?;
        let mut config = self.sidebar.node_config(node);
        match setting {
            Setting::MapBackground => self.canvas.set_background(color(value)),
            Setting::OldLines => self.canvas.set_old_lines(switch(value)?),
            Setting::CallKey => self.voice.quick.change(hotkey(value)?),
            Setting::UserName => self.sidebar.user_name = value.to_owned(),
            Setting::Autostart => {
                autostart::set(switch(value)?)?;
                self.guide.autostart = Some(autostart::enabled());
            }
            Setting::AutoUpdate => {
                self.updates.set_automatic(switch(value)?);
                if value == ON {
                    self.updates.check_now();
                }
            }
            Setting::Model => {
                if let Some((capability, _)) = capability(node) {
                    if capability == ModelCapability::Voice && self.voice.active() {
                        return Err(
                            "Идёт разговор. Модель сменится, когда он закончится.".to_owned()
                        );
                    }
                    let (provider, model) = split_model(value).ok_or("Модель не распознана.")?;
                    self.voice.set_provider(capability, provider);
                    self.voice.select_model(capability, model.to_owned());
                } else if let Some((kind, _)) = node_type(node) {
                    self.voice.set_node_type_model(kind, value.to_owned());
                } else {
                    config.model = value.to_owned();
                    self.sidebar.set_node_config(node, config);
                }
            }
            Setting::VoiceMode => {
                if self.voice.active() {
                    return Err("Идёт разговор. Режим сменится, когда он закончится.".to_owned());
                }
                self.voice.set_mode(if value == "local" {
                    VoiceMode::Local
                } else {
                    VoiceMode::GeminiLive
                });
            }
            Setting::NodeVoice | Setting::AcceptsCalls | Setting::Executor => {
                match setting {
                    Setting::NodeVoice => config.voice = value.to_owned(),
                    Setting::AcceptsCalls => config.calls_off = !switch(value)?,
                    _ => {
                        config.claude.enabled = matches!(value, "claude" | "codex");
                        config.claude.executor = if value == "codex" {
                            crate::app::claude::Executor::Codex
                        } else {
                            crate::app::claude::Executor::Claude
                        };
                        config.entity = if matches!(value, "claude" | "codex") {
                            NodeEntityKind::Agent
                        } else {
                            NodeEntityKind::from_code(value)?
                        };
                    }
                }
                self.note_config(node, &config);
                self.sidebar.set_node_config(node, config);
            }
            Setting::Tools => self.set_toolset(
                node,
                serde_json::from_str(value).map_err(|_| "Набор не прочитан.".to_owned())?,
            ),
            Setting::Workplace => self.claude.work_on_server(value == "server")?,
            Setting::InternetBackups => {
                self.sidebar.internet_backups = switch(value)?;
                self.claude.check_internet_backups();
            }
        }
        if setting == Setting::Workplace && value == "here" {
            self.run_waiting_here(None);
        }
        persistence::save_now_result(self)
    }
}

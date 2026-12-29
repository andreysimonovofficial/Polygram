//! Настройка, которую меняет Поли: что было, что стало и как вернуть.
//!
//! Решение описано в `docs/DECISIONS/ADR-028-poly-guide.md`.

use serde::{Deserialize, Serialize};

use super::Place;
use crate::app::sidebar::model::{SidebarTargetKind, AGENT_ROOT_ID};
use crate::app::sidebar::state::{ChatWidget, NodeEntityKind, SidebarMessage};
use crate::app::claude::Toolset;
use crate::app::voice::{hotkey::Hotkey, ModelCapability, ModelProvider, VoiceMode};
use crate::app::{autostart, id::unique_id, meetings::voices, persistence, PolygramApp};

/// Фон на просьбу «светлее».
pub(super) const LIGHTER: &str = "#1a1a1a";
const ON: &str = "on";
const OFF: &str = "off";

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
    fn asks_first(self) -> bool {
        !matches!(self, Self::MapBackground | Self::OldLines | Self::CallKey | Self::NodeVoice | Self::AcceptsCalls | Self::UserName)
    }

    fn of_node(self) -> bool {
        matches!(self, Self::NodeVoice | Self::AcceptsCalls | Self::Executor)
    }

    fn title(self) -> &'static str {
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

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Asked,
    Done,
    Declined,
    Returned,
}

/// Карточка в чате. Слова записаны сразу, чтобы старая карточка читалась и после удаления узла.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Change {
    pub id: String,
    pub setting: Setting,
    /// Отдел, Процесс или то, чью модель меняют; у общих настроек пусто.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub node: String,
    pub title: String,
    pub from: String,
    pub to: String,
    pub from_text: String,
    pub to_text: String,
    pub stage: Stage,
}

fn switch(value: &str) -> Result<bool, String> {
    match value.trim() {
        ON => Ok(true),
        OFF => Ok(false),
        other => Err(format!("Нужно on или off, а не «{other}».")),
    }
}

fn code(on: bool) -> String {
    if on { ON } else { OFF }.to_owned()
}

/// «#1a1a1a» → цвет.
pub(crate) fn color(value: &str) -> Option<[u8; 3]> {
    let digits = value.trim().strip_prefix('#').filter(|digits| digits.len() == 6 && digits.is_ascii())?;
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

fn hotkey(value: &str) -> Result<Hotkey, String> {
    let json = match value.trim() {
        OFF => return Ok(Hotkey::Off),
        double @ ("ctrl" | "alt" | "shift" | "win") => format!(r#"{{"double":"{double}"}}"#),
        saved => saved.to_owned(),
    };
    serde_json::from_str(&json).map_err(|_| "Клавиша: ctrl, alt, shift или win (двойное нажатие) либо off. Сочетание человек выбирает сам в настройках.".to_owned())
}

/// Чья это модель: способность Поли, все Отделы, все Процессы или один узел.
fn capability(node: &str) -> Option<(ModelCapability, &'static str)> {
    match node {
        "" | "text" | AGENT_ROOT_ID => Some((ModelCapability::Text, "Модель Поли")),
        "image" => Some((ModelCapability::Image, "Модель для картинок")),
        "video" => Some((ModelCapability::Video, "Модель для видео")),
        "voice" => Some((ModelCapability::Voice, "Модель для голоса")),
        _ => None,
    }
}

fn node_type(node: &str) -> Option<(SidebarTargetKind, &'static str)> {
    match node {
        "departments" => Some((SidebarTargetKind::Department, "Модель всех отделов")),
        "processes" => Some((SidebarTargetKind::Process, "Модель всех процессов")),
        _ => None,
    }
}

fn split_model(value: &str) -> Option<(ModelProvider, &str)> {
    let known = [("gemini:", ModelProvider::Gemini), ("litellm:", ModelProvider::LiteLlm)];
    known.into_iter().find_map(|(prefix, provider)| Some((provider, value.trim().strip_prefix(prefix)?)))
}

impl PolygramApp {
    pub(super) fn setting(&mut self, setting: Setting, node: &str) -> Result<String, String> {
        if setting.of_node() && !self.canvas.objects.iter().any(|object| object.id == node) {
            return Err("Отдел или Процесс не найден. Возьмите object_id из карты.".to_owned());
        }
        let config = self.sidebar.node_config(node);
        Ok(match setting {
            Setting::MapBackground => self.canvas.background().map_or(String::new(), |[red, green, blue]| format!("#{red:02x}{green:02x}{blue:02x}")),
            Setting::OldLines => code(self.canvas.old_lines()),
            Setting::CallKey => serde_json::to_string(&self.voice.quick.hotkey).map_err(|error| error.to_string())?,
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
                    let provider = if self.voice.provider(capability) == ModelProvider::Gemini { "gemini" } else { "litellm" };
                    format!("{provider}:{}", self.voice.selected_model(capability))
                } else if let Some((kind, _)) = node_type(node) {
                    self.voice.node_type_model(kind).to_owned()
                } else if self.canvas.objects.iter().any(|object| object.id == node) {
                    config.model
                } else {
                    return Err("Чья модель: text, image, video, voice, departments, processes или ID узла с карты.".to_owned());
                }
            }
            Setting::VoiceMode => if self.voice.mode() == VoiceMode::Local { "local" } else { "gemini" }.to_owned(),
            Setting::Executor => match config.entity {
                NodeEntityKind::Me => "me",
                NodeEntityKind::Human => "human",
                NodeEntityKind::Department => "department",
                NodeEntityKind::Agent if config.claude.enabled => "claude",
                NodeEntityKind::Agent => "agent",
            }
            .to_owned(),
            Setting::Workplace => if self.claude.works_on_server() { "server" } else { "here" }.to_owned(),
            Setting::InternetBackups => {
                if !self.claude.signed_in() {
                    return Err("Сначала человек входит в аккаунт Polygram: настройки, «Аккаунты».".to_owned());
                }
                code(self.sidebar.internet_backups)
            }
            Setting::Tools => serde_json::to_string(&self.toolset(node)).map_err(|error| error.to_string())?,
        })
    }

    /// Приводит просьбу к значению настройки, ничего не меняя.
    fn wanted(&self, setting: Setting, node: &str, value: &str) -> Result<String, String> {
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
            Setting::Executor if matches!(value, "me" | "human" | "agent" | "claude") => value.to_owned(),
            Setting::Executor => return Err("Кто отвечает: me, human, agent, claude или department (отдел, в котором лежит процесс).".to_owned()),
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
    fn setting_words(&self, setting: Setting, value: &str) -> String {
        match setting {
            Setting::MapBackground => match value {
                "" => "обычный",
                LIGHTER => "светлее",
                other => other,
            }
            .to_owned(),
            Setting::OldLines => if value == ON { "старое" } else { "новое" }.to_owned(),
            Setting::CallKey => hotkey(value).map_or_else(|_| value.to_owned(), |hotkey| hotkey.title()),
            Setting::NodeVoice if value.is_empty() => "подберётся при первом звонке".to_owned(),
            Setting::NodeVoice => voices::title(value).to_owned(),
            Setting::UserName => if value.is_empty() { "Я" } else { value }.to_owned(),
            Setting::Model if value.is_empty() => "как у приложения".to_owned(),
            Setting::Model => split_model(value).map_or_else(
                || value.to_owned(),
                |(provider, model)| format!("{}, {}", if provider == ModelProvider::Gemini { "Gemini" } else { "LiteLLM" }, if model.is_empty() { "не выбрана" } else { model }),
            ),
            Setting::VoiceMode => if value == "local" { VoiceMode::Local } else { VoiceMode::GeminiLive }.title().to_owned(),
            Setting::Executor => match value {
                "me" => "Вы",
                "human" => "другой человек",
                "department" => "отдел, в котором лежит процесс",
                "claude" => "Claude Code",
                _ => "агент для разговора",
            }
            .to_owned(),
            Setting::Tools => serde_json::from_str(value).map_or_else(|_| "ничего".to_owned(), |set| self.toolset_words(&set)),
            Setting::Workplace if value == "here" => "на этом компьютере".to_owned(),
            Setting::Workplace => self.claude.first_server().map_or_else(|| "на сервере".to_owned(), |name| format!("на сервере {name}")),
            _ => if value == ON { "включено" } else { "выключено" }.to_owned(),
        }
    }

    fn write_setting(&mut self, setting: Setting, node: &str, value: &str) -> Result<(), String> {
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
                        return Err("Идёт разговор. Модель сменится, когда он закончится.".to_owned());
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
                self.voice.set_mode(if value == "local" { VoiceMode::Local } else { VoiceMode::GeminiLive });
            }
            Setting::NodeVoice | Setting::AcceptsCalls | Setting::Executor => {
                match setting {
                    Setting::NodeVoice => config.voice = value.to_owned(),
                    Setting::AcceptsCalls => config.calls_off = !switch(value)?,
                    _ => {
                        config.claude.enabled = value == "claude";
                        config.entity = if value == "claude" { NodeEntityKind::Agent } else { NodeEntityKind::from_code(value)? };
                    }
                }
                self.note_config(node, &config);
                self.sidebar.set_node_config(node, config);
            }
            Setting::Tools => self.set_toolset(node, serde_json::from_str(value).map_err(|_| "Набор не прочитан.".to_owned())?),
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

    /// Готовит карточку. `Ok(None)` — так уже стоит.
    fn prepare_change(&mut self, setting: Setting, node: &str, value: &str) -> Result<Option<Change>, String> {
        let from = self.setting(setting, node)?;
        let to = self.wanted(setting, node, value)?;
        if from == to {
            return Ok(None);
        }
        let title = match setting {
            Setting::Model => capability(node).map(|(_, title)| title).or(node_type(node).map(|(_, title)| title)).unwrap_or(setting.title()),
            _ => setting.title(),
        };
        let poly = (setting == Setting::Tools && node == AGENT_ROOT_ID).then_some("Поли");
        let name = self.canvas.objects.iter().find(|object| object.id == node).map(|object| object.name.as_str()).or(poly);
        Ok(Some(Change {
            id: unique_id("change"),
            setting,
            node: node.to_owned(),
            title: name.map_or_else(|| title.to_owned(), |name| format!("{title}: {name}")),
            from_text: self.setting_words(setting, &from),
            to_text: self.setting_words(setting, &to),
            from,
            to,
            stage: if setting.asks_first() { Stage::Asked } else { Stage::Done },
        }))
    }

    /// Меняет настройку сразу либо готовит вопрос. Карточку показывает тот, кто вызвал.
    pub(crate) fn propose_change(&mut self, setting: Setting, node: &str, value: &str) -> Result<Option<Change>, String> {
        let change = self.prepare_change(setting, node, value)?;
        if let Some(change) = change.as_ref().filter(|change| change.stage == Stage::Done) {
            self.write_setting(setting, node, &change.to)?;
        }
        Ok(change)
    }

    fn change_message(&mut self, id: &str) -> Option<&mut SidebarMessage> {
        let messages = self.sidebar.chats.get_mut(AGENT_ROOT_ID)?;
        messages.iter_mut().rev().find(|message| message.widgets.iter().any(|widget| matches!(widget, ChatWidget::Change(change) if change.id == id)))
    }

    fn card(&mut self, id: &str) -> Option<&mut Change> {
        self.change_message(id)?.widgets.iter_mut().find_map(|widget| match widget {
            ChatWidget::Change(change) => Some(&mut **change),
            _ => None,
        })
    }

    /// Ответ человека на вопрос в карточке. Поли сама его дать не может.
    pub(crate) fn answer_change(&mut self, id: &str, yes: bool) -> Result<(), String> {
        let mut change = self.card(id).filter(|change| change.stage == Stage::Asked).ok_or("этот вопрос уже решён")?.clone();
        if !yes {
            change.stage = Stage::Declined;
            self.card(id).into_iter().for_each(|card| card.clone_from(&change));
            self.say("Хорошо, ничего не меняю.", Vec::new());
            return Ok(());
        }
        // Пока вопрос ждал, настройку могли поменять: «Было» показывает то, что вернётся.
        change.from = self.setting(change.setting, &change.node)?;
        change.from_text = self.setting_words(change.setting, &change.from);
        self.write_setting(change.setting, &change.node, &change.to)?;
        change.stage = Stage::Done;
        if let Some(message) = self.change_message(id) {
            message.text = change.words();
        }
        self.card(id).into_iter().for_each(|card| card.clone_from(&change));
        Ok(())
    }

    pub(crate) fn undo_change(&mut self, id: &str) -> Result<(), String> {
        let change = self.card(id).filter(|change| change.stage == Stage::Done).ok_or("эту настройку уже вернули")?.clone();
        if self.setting(change.setting, &change.node)? != change.to {
            return Err("потом значение изменили в настройках".to_owned());
        }
        self.write_setting(change.setting, &change.node, &change.from)?;
        self.card(id).into_iter().for_each(|card| card.stage = Stage::Returned);
        self.say("Вернула как было.", Vec::new());
        Ok(())
    }

    fn shown_changes(&self) -> Vec<Change> {
        let shown = self.sidebar.shown_session(AGENT_ROOT_ID).map(|session| session.id.clone());
        let messages = self.sidebar.chats.get(AGENT_ROOT_ID).into_iter().flatten().filter(|message| message.session_id == shown);
        let card = |widget: &ChatWidget| match widget {
            ChatWidget::Change(change) => Some((**change).clone()),
            _ => None,
        };
        messages.flat_map(|message| &message.widgets).filter_map(card).collect()
    }

    /// Последняя карточка в открытой сессии Поли в этом состоянии.
    pub(super) fn last_change(&self, stage: Stage) -> Option<Change> {
        self.shown_changes().into_iter().rfind(|change| change.stage == stage)
    }

    /// Карточки, чьё значение потом поменяли в настройках: «Вернуть» у них нет.
    pub(super) fn refresh_changes(&mut self) {
        let done = self.shown_changes().into_iter().filter(|change| change.stage == Stage::Done);
        let stale = done.filter(|change| self.setting(change.setting, &change.node).ok().as_ref() != Some(&change.to));
        self.sidebar.stale_changes = stale.map(|change| change.id).collect();
    }

    /// Команда Поли: поменять настройку по просьбе человека.
    pub(crate) fn change_by_poly(&mut self, code: &str, node: &str, value: &str) -> Result<serde_json::Value, String> {
        self.offer_change(Setting::from_code(code)?, node, value)
    }

    pub(crate) fn offer_change(&mut self, setting: Setting, node: &str, value: &str) -> Result<serde_json::Value, String> {
        let Some(change) = self.propose_change(setting, node, value)? else {
            return Ok(serde_json::json!({ "changed": false, "message": "Именно это значение уже стоит, ничего не изменено. Если просили другое, передайте другое значение." }));
        };
        let asked = change.stage == Stage::Asked;
        self.show_change(change);
        persistence::save_now_result(self)?;
        let message = if asked {
            "Пока ничего не изменено. В чате карточка с вопросом: решает человек кнопкой в карточке. Не говорите, что сделано."
        } else {
            "Сделано. В чате карточка «было и стало» с кнопкой «Вернуть»."
        };
        Ok(serde_json::json!({ "changed": !asked, "waits_for_person": asked, "message": message }))
    }

    pub(super) fn show_change(&mut self, change: Change) {
        self.say(&change.words(), vec![ChatWidget::Change(Box::new(change))]);
    }
}

impl Change {
    /// Где эта настройка лежит.
    pub(crate) fn place(&self) -> Place {
        Place::Setting { setting: self.setting, node: self.node.clone() }
    }

    pub(crate) fn yes(&self) -> &'static str {
        match self.setting {
            Setting::Tools => "Выдать",
            _ if self.to == ON => "Да, включить",
            _ => "Да",
        }
    }

    pub(crate) fn no(&self) -> &'static str {
        if self.setting == Setting::Tools { "Не нужно" } else { "Не надо" }
    }

    /// Что Поли говорит вместе с карточкой.
    fn words(&self) -> String {
        match (self.setting, self.stage == Stage::Asked) {
            (Setting::MapBackground, _) if self.to == LIGHTER => "Сделала фон светлее.",
            (Setting::Autostart, true) if self.to == ON => "Polygram будет запускаться при включении компьютера. Включить?",
            (Setting::Autostart, false) if self.to == ON => "Включила. Polygram откроется вместе с Windows.",
            (Setting::Tools, true) => "Подобрала инструменты. Выдать?",
            (Setting::Tools, false) => "Готово, инструменты выданы.",
            (_, true) => "Поменять эту настройку?",
            (_, false) => "Готово, поменяла.",
        }
        .to_owned()
    }
}

//! Настройка, которую меняет Поли: что было, что стало и как вернуть.
//!
//! Решение описано в `docs/DECISIONS/ADR-028-poly-guide.md`.

use serde::{Deserialize, Serialize};

use super::Place;
use crate::app::claude::Toolset;
use crate::app::sidebar::model::{SidebarTargetKind, AGENT_ROOT_ID};
use crate::app::sidebar::state::{ChatWidget, NodeEntityKind, SidebarMessage};
use crate::app::voice::{hotkey::Hotkey, ModelCapability, ModelProvider, VoiceMode};
use crate::app::{autostart, id::unique_id, meetings::voices, persistence, PolygramApp};

mod setting;
pub use setting::*;

/// Фон на просьбу «светлее».
pub(super) const LIGHTER: &str = "#1a1a1a";
const ON: &str = "on";
const OFF: &str = "off";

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

impl PolygramApp {
    /// Готовит карточку. `Ok(None)` — так уже стоит.
    fn prepare_change(
        &mut self,
        setting: Setting,
        node: &str,
        value: &str,
    ) -> Result<Option<Change>, String> {
        let from = self.setting(setting, node)?;
        let to = self.wanted(setting, node, value)?;
        if from == to {
            return Ok(None);
        }
        let title = match setting {
            Setting::Model => capability(node)
                .map(|(_, title)| title)
                .or(node_type(node).map(|(_, title)| title))
                .unwrap_or(setting.title()),
            _ => setting.title(),
        };
        let poly = (setting == Setting::Tools && node == AGENT_ROOT_ID).then_some("Поли");
        let name = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == node)
            .map(|object| object.name.as_str())
            .or(poly);
        Ok(Some(Change {
            id: unique_id("change"),
            setting,
            node: node.to_owned(),
            title: name.map_or_else(|| title.to_owned(), |name| format!("{title}: {name}")),
            from_text: self.setting_words(setting, &from),
            to_text: self.setting_words(setting, &to),
            from,
            to,
            stage: if setting.asks_first() {
                Stage::Asked
            } else {
                Stage::Done
            },
        }))
    }

    /// Меняет настройку сразу либо готовит вопрос. Карточку показывает тот, кто вызвал.
    pub(crate) fn propose_change(
        &mut self,
        setting: Setting,
        node: &str,
        value: &str,
    ) -> Result<Option<Change>, String> {
        let change = self.prepare_change(setting, node, value)?;
        if let Some(change) = change.as_ref().filter(|change| change.stage == Stage::Done) {
            self.write_setting(setting, node, &change.to)?;
        }
        Ok(change)
    }

    fn change_message(&mut self, id: &str) -> Option<&mut SidebarMessage> {
        let messages = self.sidebar.chats.get_mut(AGENT_ROOT_ID)?;
        messages.iter_mut().rev().find(|message| {
            message
                .widgets
                .iter()
                .any(|widget| matches!(widget, ChatWidget::Change(change) if change.id == id))
        })
    }

    fn card(&mut self, id: &str) -> Option<&mut Change> {
        self.change_message(id)?
            .widgets
            .iter_mut()
            .find_map(|widget| match widget {
                ChatWidget::Change(change) => Some(&mut **change),
                _ => None,
            })
    }

    /// Ответ человека на вопрос в карточке. Поли сама его дать не может.
    pub(crate) fn answer_change(&mut self, id: &str, yes: bool) -> Result<(), String> {
        let mut change = self
            .card(id)
            .filter(|change| change.stage == Stage::Asked)
            .ok_or("этот вопрос уже решён")?
            .clone();
        if !yes {
            change.stage = Stage::Declined;
            self.card(id)
                .into_iter()
                .for_each(|card| card.clone_from(&change));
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
        self.card(id)
            .into_iter()
            .for_each(|card| card.clone_from(&change));
        Ok(())
    }

    pub(crate) fn undo_change(&mut self, id: &str) -> Result<(), String> {
        let change = self
            .card(id)
            .filter(|change| change.stage == Stage::Done)
            .ok_or("эту настройку уже вернули")?
            .clone();
        if self.setting(change.setting, &change.node)? != change.to {
            return Err("потом значение изменили в настройках".to_owned());
        }
        self.write_setting(change.setting, &change.node, &change.from)?;
        self.card(id)
            .into_iter()
            .for_each(|card| card.stage = Stage::Returned);
        self.say("Вернула как было.", Vec::new());
        Ok(())
    }

    fn shown_changes(&self) -> Vec<Change> {
        let shown = self
            .sidebar
            .shown_session(AGENT_ROOT_ID)
            .map(|session| session.id.clone());
        let messages = self
            .sidebar
            .chats
            .get(AGENT_ROOT_ID)
            .into_iter()
            .flatten()
            .filter(|message| message.session_id == shown);
        let card = |widget: &ChatWidget| match widget {
            ChatWidget::Change(change) => Some((**change).clone()),
            _ => None,
        };
        messages
            .flat_map(|message| &message.widgets)
            .filter_map(card)
            .collect()
    }

    /// Последняя карточка в открытой сессии Поли в этом состоянии.
    pub(super) fn last_change(&self, stage: Stage) -> Option<Change> {
        self.shown_changes()
            .into_iter()
            .rfind(|change| change.stage == stage)
    }

    /// Карточки, чьё значение потом поменяли в настройках: «Вернуть» у них нет.
    pub(super) fn refresh_changes(&mut self) {
        let done = self
            .shown_changes()
            .into_iter()
            .filter(|change| change.stage == Stage::Done);
        let stale = done.filter(|change| {
            self.setting(change.setting, &change.node).ok().as_ref() != Some(&change.to)
        });
        self.sidebar.stale_changes = stale.map(|change| change.id).collect();
    }

    /// Команда Поли: поменять настройку по просьбе человека.
    pub(crate) fn change_by_poly(
        &mut self,
        code: &str,
        node: &str,
        value: &str,
    ) -> Result<serde_json::Value, String> {
        self.offer_change(Setting::from_code(code)?, node, value)
    }

    pub(crate) fn offer_change(
        &mut self,
        setting: Setting,
        node: &str,
        value: &str,
    ) -> Result<serde_json::Value, String> {
        let Some(change) = self.propose_change(setting, node, value)? else {
            return Ok(
                serde_json::json!({ "changed": false, "message": "Именно это значение уже стоит, ничего не изменено. Если просили другое, передайте другое значение." }),
            );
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
        Place::Setting {
            setting: self.setting,
            node: self.node.clone(),
        }
    }

    pub(crate) fn yes(&self) -> &'static str {
        match self.setting {
            Setting::Tools => "Выдать",
            _ if self.to == ON => "Да, включить",
            _ => "Да",
        }
    }

    pub(crate) fn no(&self) -> &'static str {
        if self.setting == Setting::Tools {
            "Не нужно"
        } else {
            "Не надо"
        }
    }

    /// Что Поли говорит вместе с карточкой.
    fn words(&self) -> String {
        match (self.setting, self.stage == Stage::Asked) {
            (Setting::MapBackground, _) if self.to == LIGHTER => "Сделала фон светлее.",
            (Setting::Autostart, true) if self.to == ON => {
                "Polygram будет запускаться при включении компьютера. Включить?"
            }
            (Setting::Autostart, false) if self.to == ON => {
                "Включила. Polygram откроется вместе с Windows."
            }
            (Setting::Tools, true) => "Подобрала инструменты. Выдать?",
            (Setting::Tools, false) => "Готово, инструменты выданы.",
            (_, true) => "Поменять эту настройку?",
            (_, false) => "Готово, поменяла.",
        }
        .to_owned()
    }
}

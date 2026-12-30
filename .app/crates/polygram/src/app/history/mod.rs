//! История: кто, что, когда и на каком основании изменил. Изменение карты можно вернуть.
//!
//! Решение описано в `docs/DECISIONS/ADR-023-history.md`.

mod undo;
pub(crate) mod window;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::PathBuf;

use chrono::{DateTime, Local, Utc};
use polygram_core::{Command, Scope};
use serde::{Deserialize, Serialize};

use super::{id::unique_id, persistence, sidebar::state::NodeAgentConfig, PolygramApp};

/// Сколько дней запись лежит в карте. В файле истории она остаётся навсегда.
const KEPT_DAYS: i64 = 30;
const MOST: usize = 3_000;
/// Правки одного поля подряд — одно изменение: набор текста не растягивается на сотню строк.
const SAME_MINUTES: i64 = 2;
const SERVICE: &str = "Сервис";

/// Одно событие.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Entry {
    pub id: String,
    pub at: DateTime<Utc>,
    pub who: String,
    /// Компьютер, на котором это произошло.
    pub device: String,
    pub what: String,
    /// Отдел или Процесс; пусто — вся карта.
    pub object: String,
    /// Файл, ссылка, сервис или просьба, из-за которых это сделано.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub basis: String,
    /// Команды, которые возвращают прежнее состояние.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub undo: Vec<Command>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub returned: bool,
}

/// Откуда взялось число: кто и когда его записал и на чём оно стоит.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Origin {
    pub at: DateTime<Utc>,
    pub who: String,
    pub basis: String,
}

#[derive(Default)]
pub(crate) struct History {
    entries: Vec<Entry>,
    /// Ключ — «объект/показатель».
    origins: BTreeMap<String, Origin>,
    /// Сколько команд карты уже записано.
    seen: usize,
    /// Запись, которая после первой строки в файле ещё менялась.
    unsaved: Option<String>,
    pub(crate) revision: u64,
    pub(crate) search: String,
    pub(crate) message: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct HistorySnapshot {
    entries: Vec<Entry>,
    origins: BTreeMap<String, Origin>,
}

pub(crate) fn origin_key(object: &str, entry: &str) -> String {
    format!("{object}/{entry}")
}

fn device() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

impl History {
    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub(crate) fn origins(&self) -> &BTreeMap<String, Origin> {
        &self.origins
    }

    pub(crate) fn origin(&self, object: &str, entry: &str) -> Option<&Origin> {
        self.origins.get(&origin_key(object, entry))
    }

    pub(crate) fn snapshot(&self) -> HistorySnapshot {
        HistorySnapshot {
            entries: self.entries.clone(),
            origins: self.origins.clone(),
        }
    }

    pub(crate) fn restore(&mut self, snapshot: HistorySnapshot, commands: usize) {
        (self.entries, self.origins, self.seen) = (snapshot.entries, snapshot.origins, commands);
    }

    /// Карту заменили целиком: её прошлые команды записал тот, кто их дал.
    pub(crate) fn skip_to(&mut self, commands: usize) {
        self.seen = commands;
    }

    pub(crate) fn adopt_origins(&mut self, origins: BTreeMap<String, Origin>) {
        self.origins = origins;
    }

    /// Записи одного дня с другого компьютера. Новые уходят и в файл.
    pub(crate) fn adopt(
        &mut self,
        day: &str,
        computer: &str,
        entries: Vec<Entry>,
        file: &std::path::Path,
    ) {
        let known: BTreeSet<String> = self.entries.iter().map(|entry| entry.id.clone()).collect();
        append(
            file,
            entries.iter().filter(|entry| !known.contains(&entry.id)),
        );
        self.entries
            .retain(|entry| entry.device != computer || entry.day() != day);
        self.entries.extend(entries);
        self.entries
            .sort_by(|one, other| (one.at, &one.id).cmp(&(other.at, &other.id)));
        self.revision += 1;
    }

    fn push(&mut self, mut entry: Entry) -> &Entry {
        (entry.id, entry.at, entry.device) = (unique_id("event"), Utc::now(), device());
        self.entries.push(entry);
        let oldest = Utc::now() - chrono::Duration::days(KEPT_DAYS);
        let extra = self.entries.len().saturating_sub(MOST);
        self.entries.drain(..extra);
        self.entries.retain(|entry| entry.at >= oldest);
        self.revision += 1;
        &self.entries[self.entries.len() - 1]
    }
}

impl Entry {
    /// День по UTC: у двух компьютеров он одинаковый.
    pub(crate) fn day(&self) -> String {
        self.at.format("%Y-%m-%d").to_string()
    }

    pub(crate) fn time(&self) -> String {
        self.at
            .with_timezone(&Local)
            .format("%d.%m.%Y %H:%M")
            .to_string()
    }
}

fn append<'a>(file: &std::path::Path, entries: impl Iterator<Item = &'a Entry>) {
    let lines: String = entries
        .filter_map(|entry| serde_json::to_string(entry).ok())
        .map(|line| line + "\n")
        .collect();
    if lines.is_empty() {
        return;
    }
    let opened = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file);
    if let Err(error) = opened.and_then(|mut file| file.write_all(lines.as_bytes())) {
        eprintln!("История не дописана в файл: {error}");
    }
}

impl PolygramApp {
    /// Событие, которое не меняет саму карту: разрешение, автопилот, утверждение.
    pub(crate) fn note(&mut self, who: &str, what: String, object: &str, basis: &str) {
        let entry = Entry {
            who: who.to_owned(),
            what,
            object: object.to_owned(),
            basis: basis.to_owned(),
            ..Entry::default()
        };
        self.write_down(entry);
    }

    fn write_down(&mut self, entry: Entry) {
        let file = self.history_file();
        if let Some(id) = self.history.unsaved.take() {
            append(
                &file,
                self.history.entries.iter().filter(|entry| entry.id == id),
            );
        }
        append(&file, std::iter::once(self.history.push(entry)));
    }

    pub(crate) fn note_user(&mut self, what: String, object: &str) {
        let who = self.user_shown();
        self.note(&who, what, object, "");
    }

    pub(crate) fn user_shown(&self) -> String {
        self.person_name(super::sidebar::model::USER_ROOT_ID)
            .unwrap_or_default()
    }

    /// Имя того, кто работал в чате узла.
    pub(crate) fn author(&self, node: &str) -> String {
        match node {
            super::sidebar::model::AGENT_ROOT_ID => "Поли".to_owned(),
            super::sidebar::model::USER_ROOT_ID => self.user_shown(),
            _ => format!(
                "Агент «{}»",
                self.person_name(node).unwrap_or_else(|| node.to_owned())
            ),
        }
    }

    /// Смена исполнителя и его прав тоже попадает в историю.
    pub(crate) fn note_config(&mut self, id: &str, new: &NodeAgentConfig) {
        let old = self.sidebar.node_config(id);
        if old.entity != new.entity {
            self.note_user(
                format!(
                    "Исполнитель: {} → {}",
                    old.entity.title(),
                    new.entity.title()
                ),
                id,
            );
        }
        let (was, now) = (&old.claude, &new.claude);
        if was.enabled != now.enabled {
            self.note_user(
                format!(
                    "Claude Code {}",
                    if now.enabled {
                        "включён"
                    } else {
                        "выключен"
                    }
                ),
                id,
            );
        }
        if was.access != now.access {
            self.note_user(
                format!("Доступ: {} → {}", was.access.title(), now.access.title()),
                id,
            );
        }
        if was.daily_limit != now.daily_limit {
            let limit = now
                .daily_limit
                .map_or_else(|| "снят".to_owned(), super::spending::dollars);
            self.note_user(format!("Предел расходов на день: {limit}"), id);
        }
        if was.connections != now.connections {
            let list = if now.connections.is_empty() {
                "нет".to_owned()
            } else {
                super::claude::plugin_words(&now.connections)
            };
            self.note_user(format!("Подключения агента: {list}"), id);
        }
    }

    pub(crate) fn history_file(&self) -> PathBuf {
        persistence::beside(self, "polygram.history.jsonl")
    }

    /// Изменения, накопившиеся с прошлой записи, сделал человек.
    pub(crate) fn record_user(&mut self) {
        if self.engine.command_journal().len() != self.history.seen {
            let who = self.user_shown();
            self.record(&who, "");
        }
    }

    /// Подписывает новые команды карты тем, кто их дал.
    pub(crate) fn record(&mut self, who: &str, basis: &str) {
        self.record_since(
            who,
            basis,
            Utc::now() - chrono::Duration::minutes(SAME_MINUTES),
        );
    }

    /// Сервис присылает одно и то же число весь день: это одна запись, а не тысяча.
    pub(crate) fn record_service(&mut self, name: &str) {
        self.record_since(SERVICE, name, Utc::now() - chrono::Duration::days(1));
    }

    fn record_since(&mut self, who: &str, basis: &str, since: DateTime<Utc>) {
        let total = self.engine.command_journal().len();
        let from = std::mem::replace(&mut self.history.seen, total).min(total);
        for index in from..total {
            let command = self.engine.command_journal()[index].clone();
            let Some((object, what)) = undo::describe(self, &command, index) else {
                continue;
            };
            if let Some(key) = undo::fact_of(&command) {
                self.history.origins.insert(
                    key,
                    Origin {
                        at: Utc::now(),
                        who: who.to_owned(),
                        basis: basis.to_owned(),
                    },
                );
            }
            let undo = undo::inverse(self.engine.command_journal(), index);
            // Человек правит подряд, а числа разных показателей от сервиса приходят вперемешку.
            let depth = if who == SERVICE { usize::MAX } else { 1 };
            let same = |last: &Entry| {
                let same = undo.len() == 1
                    && last.undo.len() == 1
                    && undo::same_field(&last.undo[0], &undo[0], who == SERVICE);
                same && !last.returned && last.who == who && last.basis == basis && last.at > since
            };
            let recent = self.history.entries.iter().rev().take(depth).position(same);
            if let Some(index) = recent.map(|back| self.history.entries.len() - 1 - back) {
                // Возврат ведёт к тому, что было до первой из подряд идущих правок.
                let what = undo::joined(self, &self.history.entries[index].undo[0], &command)
                    .unwrap_or(what);
                let last = &mut self.history.entries[index];
                last.what = what;
                self.history.unsaved = Some(last.id.clone());
                self.history.revision += 1;
                continue;
            }
            let entry = Entry {
                who: who.to_owned(),
                what,
                object,
                basis: basis.to_owned(),
                undo,
                ..Entry::default()
            };
            self.write_down(entry);
        }
    }

    /// Возвращает то, что было до этой записи. Более поздние правки других полей остаются.
    pub(crate) fn return_change(&mut self, id: &str) -> Result<(), String> {
        self.record_user();
        let position = self
            .history
            .entries
            .iter()
            .position(|entry| entry.id == id && !entry.returned)
            .ok_or("Это изменение уже вернули.")?;
        let entry = self.history.entries[position].clone();
        if entry.undo.is_empty() {
            return Err("Это событие вернуть нельзя.".to_owned());
        }
        let mut failed = None;
        let mut done = 0;
        for command in entry.undo {
            match self.engine.apply(Scope::Root, command) {
                Ok(_) => done += 1,
                Err(error) => failed = Some(error.to_string()),
            }
        }
        self.sync_canvas_from_engine();
        if done == 0 {
            return Err(format!(
                "Вернуть не получилось: {}",
                failed.unwrap_or_default()
            ));
        }
        self.history.entries[position].returned = true;
        let who = self.user_shown();
        self.record(&who, &format!("Возврат: {}", entry.what));
        persistence::save_now_result(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_app;
    use polygram_core::{Direction, MetricKind, MetricValue, NodeKind};

    fn add(id: &str, kind: NodeKind, parent: Option<&str>) -> Command {
        Command::AddObject {
            id: Some(id.to_owned()),
            name: id.to_owned(),
            kind,
            author: None,
            at: None,
            parent: parent.map(str::to_owned),
            icon: None,
            description: None,
            direction: None,
        }
    }

    fn shop() -> (PolygramApp, PathBuf) {
        let (mut app, directory) = test_app(&unique_id("history"));
        app.history.skip_to(0);
        app.apply_batch(vec![
            add("d", NodeKind::Department, None),
            add("p", NodeKind::Process, Some("d")),
            Command::AddMetricDef {
                id: Some("m".to_owned()),
                name: "Заявки".to_owned(),
                kind: MetricKind::Number,
                unit: "шт.".to_owned(),
                api: None,
            },
            Command::AddMetricEntry {
                object: "p".to_owned(),
                dir: Direction::Result,
                id: Some("e".to_owned()),
                metric_def: "m".to_owned(),
                name: "Заявки".to_owned(),
                value: MetricValue::Number(0.0),
                required: MetricValue::Null,
                max: None,
                fact: MetricValue::Null,
            },
        ]);
        app.record_user();
        (app, directory)
    }

    fn value(app: &PolygramApp) -> MetricValue {
        let (_, entry) = app.engine.find_entry("p", "e").unwrap();
        app.engine.values().value[entry.idx()].clone()
    }

    fn set(app: &mut PolygramApp, to: f64) {
        app.apply_cmd(Command::SetValue {
            object: "p".to_owned(),
            entry: "e".to_owned(),
            value: MetricValue::Number(to),
        });
    }

    #[test]
    fn every_change_has_an_author_and_can_be_returned() {
        let (mut app, directory) = shop();
        set(&mut app, 5.0);
        app.record("Агент «p»", "отчёт.xlsx");
        set(&mut app, 9.0);
        app.record_user();
        let last: Vec<_> = app.history.entries.iter().rev().take(2).cloned().collect();
        assert_eq!(
            (last[0].what.as_str(), last[1].what.as_str()),
            ("Заявки: 5 шт. → 9 шт.", "Заявки: 0 шт. → 5 шт.")
        );
        assert_eq!(
            (last[1].who.as_str(), last[1].basis.as_str()),
            ("Агент «p»", "отчёт.xlsx")
        );
        assert_eq!(app.history.origin("p", "e").unwrap().who, app.user_shown());
        app.return_change(&last[0].id).unwrap();
        assert_eq!(value(&app), MetricValue::Number(5.0));
        assert!(
            app.return_change(&last[0].id).is_err(),
            "второй раз не возвращается"
        );
        let text = std::fs::read_to_string(app.history_file()).unwrap();
        assert!(text.contains("отчёт.xlsx") && text.contains("Возврат"));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_removed_department_returns_with_everything_inside() {
        let (mut app, directory) = shop();
        set(&mut app, 7.0);
        app.record_user();
        let before = app.engine.geometry().objects.len();
        app.apply_cmd(Command::RemoveObject {
            object: "d".to_owned(),
        });
        app.record_user();
        let id = app.history.entries.last().unwrap().id.clone();
        assert!(
            app.canvas.objects.iter().all(|object| object.id != "p")
                || app.engine.geometry().objects.len() < before
        );
        app.return_change(&id).unwrap();
        assert_eq!(
            (app.engine.geometry().objects.len(), value(&app)),
            (before, MetricValue::Number(7.0))
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_removed_metric_returns_with_its_service() {
        let (mut app, directory) = shop();
        set(&mut app, 7.0);
        let binding = crate::app::sources::model::MetricBinding {
            object: "p".to_owned(),
            entry: "e".to_owned(),
        };
        let mut source = crate::app::sources::model::SourceConfig::new();
        source.metrics.push(serde_json::from_value(serde_json::json!({ "id": "views", "name": "Просмотры", "path": "views", "icon": "", "kind": "number", "unit": "", "scale": 1.0, "value": { "kind": "Number", "value": 7.0 }, "updated_at": null })).unwrap());
        let id = source.id.clone();
        app.sources.registry_mut().add_source(source);
        app.sources.add_binding(&id, "views", binding.clone());
        app.record_user();
        app.apply_cmd(Command::RemoveMetricEntry {
            object: "p".to_owned(),
            entry: "e".to_owned(),
        });
        app.record_user();
        assert!(app.engine.find_entry("p", "e").is_err());
        let removed = app.history.entries.last().unwrap().id.clone();
        app.return_change(&removed).unwrap();
        assert_eq!(value(&app), MetricValue::Number(7.0));
        let kept = app
            .sources
            .registry_mut()
            .sources()
            .iter()
            .find(|source| source.id == id)
            .unwrap()
            .metrics[0]
            .bindings
            .clone();
        assert_eq!(kept, [binding]);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_service_writes_one_line_a_day() {
        let (mut app, directory) = shop();
        for value in [3.0, 4.0, 8.0] {
            set(&mut app, value);
            app.record_service("YouTube");
        }
        let written: Vec<_> = app
            .history
            .entries
            .iter()
            .filter(|entry| entry.who == SERVICE)
            .collect();
        assert_eq!(
            (written.len(), written[0].what.as_str()),
            (1, "Заявки: 0 шт. → 8 шт.")
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn the_window_shows_the_author_and_the_return_button() {
        use crate::app::test_support::{run_ui, viewport_input};
        let (mut app, directory) = shop();
        let params =
            serde_json::json!({ "agent_node": "agent-poly", "object_id": "p", "name": "Продажи" });
        crate::app::mcp::commands::execute(&mut app, "rename_object", params).unwrap();
        app.open_settings(crate::app::settings_window::Section::History);
        let context = egui::Context::default();
        let mut text = String::new();
        for _ in 0..2 {
            let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            let output = run_ui(&context, input, |ctx| {
                crate::app::settings_window::render(&mut app, ctx)
            });
            text = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned() + "\n"),
                    _ => None,
                })
                .collect();
        }
        for expected in [
            "Название: «p» → «Продажи»",
            "Поли · Продажи",
            "Вернуть",
            "Сохранить в таблицу",
        ] {
            assert!(text.contains(expected), "нет «{expected}»: {text}");
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn typing_is_one_change_and_returns_to_the_beginning() {
        let (mut app, directory) = shop();
        let count = app.history.entries.len();
        for name in ["П", "Пр", "Продажи"] {
            app.apply_cmd(Command::RenameObject {
                object: "p".to_owned(),
                name: name.to_owned(),
            });
            app.record_user();
        }
        assert_eq!(app.history.entries.len(), count + 1);
        let entry = app.history.entries.last().unwrap().clone();
        assert_eq!(entry.what, "Название: «p» → «Продажи»");
        app.return_change(&entry.id).unwrap();
        assert!(app.canvas.objects.iter().any(|object| object.name == "p"));
        std::fs::remove_dir_all(directory).unwrap();
    }
}

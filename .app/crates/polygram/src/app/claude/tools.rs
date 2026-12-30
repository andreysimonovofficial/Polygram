//! Окно «Инструменты»: плагины и навыки одного узла или Поли.
//!
//! Решение описано в `docs/DECISIONS/ADR-037-agent-tools.md`.

use std::collections::BTreeSet;

use egui::{Align, Frame, Layout, Margin, RichText, ScrollArea, Ui, Vec2};
use egui_lucide::Lucide;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use super::connections::{
    self, give, given_of, reads, title, Connection, Given, Inventory, CHROME,
};
use crate::app::controls::{self, plain_button};
use crate::app::guide::Setting;
use crate::app::sidebar::model::AGENT_ROOT_ID;
use crate::app::sidebar::style;
use crate::app::{persistence, PolygramApp};

/// Здесь человек подключает плагины к Claude и входит в них.
const PAGE: &str = "https://claude.ai/customize/connectors";
const EDGE: Margin = Margin {
    left: 24,
    top: 0,
    right: 24,
    bottom: 16,
};

/// Что открыто в окне.
pub(crate) struct ToolsView {
    pub(crate) node: String,
    skills: bool,
    plugin: Option<String>,
    /// Человек ушёл на страницу Claude: после возвращения список спрашивается заново.
    left: bool,
    error: String,
    /// Открыли сам навык: окно больше не нужно.
    done: bool,
}

impl ToolsView {
    pub(crate) fn of(node: &str) -> Self {
        Self {
            node: node.to_owned(),
            skills: false,
            plugin: None,
            left: false,
            error: String::new(),
            done: false,
        }
    }
}

/// Набор узла целиком: в таком виде Поли его предлагает, а человек выдаёт.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Toolset {
    pub(crate) plugins: Vec<String>,
    /// Навыки библиотеки Polygram.
    pub(crate) skills: Vec<String>,
    /// Выключенные навыки Claude.
    pub(crate) skills_off: Vec<String>,
}

fn small(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .font(style::regular(12.0))
        .color(style::TEXT_MUTED)
}

fn count(tools: usize, given: &Given) -> String {
    match given {
        Given::Nothing => "выключен".to_owned(),
        Given::All => "целиком".to_owned(),
        Given::Some(some) => format!("{} из {tools}", some.len()),
    }
}

fn about(plugin: &Connection) -> String {
    let words = match plugin.tools.len() {
        0 => String::new(),
        count => format!("Инструментов: {count}"),
    };
    match plugin {
        _ if plugin.name == CHROME => {
            "Ваш Chrome под Вашими входами. Нажатия ждут «Разрешить»".to_owned()
        }
        Connection { ready: false, .. } => "Нужен вход".to_owned(),
        Connection { asleep: true, .. } if words.is_empty() => {
            "Сервис сейчас не отвечает".to_owned()
        }
        Connection { asleep: true, .. } => format!("{words}. Сервис сейчас не отвечает"),
        _ => words,
    }
}

impl PolygramApp {
    pub(crate) fn toolset(&self, node: &str) -> Toolset {
        let config = self.sidebar.node_config(node);
        let mut set = Toolset {
            plugins: config.claude.connections,
            skills: self.skills_of(node),
            skills_off: config.claude.skills_off,
        };
        for list in [&mut set.plugins, &mut set.skills, &mut set.skills_off] {
            list.sort();
        }
        set
    }

    pub(crate) fn set_toolset(&mut self, node: &str, set: Toolset) {
        let mut config = self.sidebar.node_config(node);
        (
            config.claude.connections,
            config.skills,
            config.claude.skills_off,
        ) = (set.plugins, set.skills, set.skills_off);
        self.note_config(node, &config);
        self.sidebar.set_node_config(node, config);
        persistence::save_now(self);
    }

    /// Плагины и навыки Claude получает только исполнитель Claude Code. У Поли им пользуется её помощник.
    pub(crate) fn takes_plugins(&self, node: &str) -> bool {
        node == AGENT_ROOT_ID
            || self.executor_of(node).is_none() && self.sidebar.node_config(node).claude.enabled
    }

    pub(crate) fn toolset_words(&self, set: &Toolset) -> String {
        let names: Vec<String> = self
            .skills()
            .into_iter()
            .filter(|(id, ..)| set.skills.contains(id))
            .map(|(_, name, _)| name)
            .collect();
        let parts = [
            if set.plugins.is_empty() {
                String::new()
            } else {
                connections::words(&set.plugins)
            },
            if names.is_empty() {
                String::new()
            } else {
                format!("навыки: {}", names.join(", "))
            },
            if set.skills_off.is_empty() {
                String::new()
            } else {
                format!("без навыков: {}", set.skills_off.join(", "))
            },
        ];
        let words = parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("; ");
        if words.is_empty() {
            "ничего".to_owned()
        } else {
            words
        }
    }

    /// Список для Поли: что есть и что уже выдано этому узлу.
    pub(crate) fn tools_for_poly(&mut self, node: &str) -> Result<JsonValue, String> {
        self.setting_exists(node)?;
        let Some(inventory) = self.inventory(false).cloned() else {
            return Ok(
                json!({ "ready": false, "message": "Список ещё собирается, это несколько секунд. Скажи об этом и спроси его снова." }),
            );
        };
        let set = self.toolset(node);
        let plugins = std::iter::once(Connection {
            name: CHROME.to_owned(),
            ready: true,
            ..Connection::default()
        })
        .chain(inventory.list);
        let plugins = plugins.map(|plugin| {
            let (read, change): (Vec<_>, Vec<_>) = plugin.tools.iter().partition(|tool| reads(tool));
            json!({ "name": title(&plugin.name), "given": count(plugin.tools.len(), &given_of(&set.plugins, &plugin.name)),
                "needs_login": !plugin.ready, "read_tools": read, "change_tools": change })
        });
        let own = self.skills().into_iter().map(|(id, name, about)| json!({ "on": set.skills.contains(&id), "name": name, "about": about }));
        let claude = inventory.skills.iter().map(|skill| {
            json!({ "on": !set.skills_off.contains(&skill.name), "name": skill.name, "about": skill.about.chars().take(160).collect::<String>() })
        });
        Ok(
            json!({ "ready": true, "takes_plugins": self.takes_plugins(node), "plugins": plugins.collect::<Vec<_>>(), "skills": own.chain(claude).collect::<Vec<_>>() }),
        )
    }

    /// Поли подобрала набор. Выдаёт его человек кнопкой в карточке.
    pub(crate) fn offer_tools(
        &mut self,
        node: &str,
        params: &JsonValue,
    ) -> Result<JsonValue, String> {
        self.setting_exists(node)?;
        let inventory = self.inventory(false).cloned().unwrap_or_default();
        let mut set = self.toolset(node);
        let same = |one: &str, other: &str| {
            title(one).to_lowercase() == title(other).trim().to_lowercase()
        };
        let chrome = Connection {
            name: CHROME.to_owned(),
            ready: true,
            ..Connection::default()
        };
        for asked in params["plugins"].as_array().into_iter().flatten() {
            let name = asked["name"].as_str().unwrap_or_default();
            let plugin = inventory
                .list
                .iter()
                .chain([&chrome])
                .find(|plugin| same(&plugin.name, name));
            let plugin = plugin
                .ok_or_else(|| format!("Плагина «{name}» нет. Возьми названия из list_tools."))?;
            let only: BTreeSet<String> = asked["only"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|tool| tool.as_str().map(str::to_owned))
                .collect();
            if let Some(strange) = only.iter().find(|tool| !plugin.tools.contains(tool)) {
                return Err(format!("У «{name}» нет инструмента {strange}."));
            }
            let given = match asked["tools"].as_str() {
                _ if !only.is_empty() => Given::Some(only),
                Some("none") => Given::Nothing,
                Some("all") => Given::All,
                Some("read") => reading(plugin),
                _ => {
                    return Err(
                        "tools: all, read или none; отдельные инструменты — в only.".to_owned()
                    )
                }
            };
            if given == Given::Nothing && asked["tools"] == "read" {
                return Err(format!(
                    "У «{name}» нет инструментов, которые только читают."
                ));
            }
            give(&mut set.plugins, &plugin.name, given);
        }
        let own = self.skills();
        for (list, on) in [("skills_on", true), ("skills_off", false)] {
            for name in params[list]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(JsonValue::as_str)
            {
                let known = own
                    .iter()
                    .find(|(_, known, _)| known.to_lowercase() == name.trim().to_lowercase());
                if let Some((id, ..)) = known {
                    switch(&mut set.skills, id, on);
                } else if inventory.skills.iter().any(|skill| skill.name == name) {
                    switch(&mut set.skills_off, name, !on);
                } else {
                    return Err(format!(
                        "Навыка «{name}» нет. Возьми названия из list_tools."
                    ));
                }
            }
        }
        if !set.plugins.is_empty() && !self.takes_plugins(node) {
            return Err("Плагинами пользуется только исполнитель Claude Code. Сначала предложи change_setting executor=claude, а набор — после «Да» человека.".to_owned());
        }
        let value = serde_json::to_string(&set).map_err(|error| error.to_string())?;
        self.offer_change(Setting::Tools, node, &value)
    }

    fn setting_exists(&self, node: &str) -> Result<(), String> {
        let known =
            node == AGENT_ROOT_ID || self.canvas.objects.iter().any(|object| object.id == node);
        known.then_some(()).ok_or_else(|| {
            "Отдел или Процесс не найден. Возьмите object_id из карты; Поли — agent-poly."
                .to_owned()
        })
    }
}

/// Инструменты плагина, которые только читают.
fn reading(plugin: &Connection) -> Given {
    let tools: BTreeSet<String> = plugin
        .tools
        .iter()
        .filter(|tool| reads(tool))
        .cloned()
        .collect();
    if tools.is_empty() {
        Given::Nothing
    } else {
        Given::Some(tools)
    }
}

fn switch(list: &mut Vec<String>, name: &str, on: bool) {
    list.retain(|known| known != name);
    if on {
        list.push(name.to_owned());
        list.sort();
    }
}

/// Окно. `true` — его закрывают.
pub(crate) fn show(ui: &mut Ui, app: &mut PolygramApp, view: &mut ToolsView) -> bool {
    let back = view.left
        && ui.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::WindowFocused(true)))
        });
    view.left &= !back;
    let inventory = app.inventory(back).cloned();
    let (loading, error) = app.inventory_state();
    let error = error.map(str::to_owned);
    if loading {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(400));
    }
    let name = match app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == view.node)
    {
        Some(object) => object.name.clone(),
        None => "Поли".to_owned(),
    };
    let before = app.toolset(&view.node);
    let mut set = before.clone();
    let inventory = inventory.unwrap_or_default();
    let open = view
        .plugin
        .as_ref()
        .and_then(|open| inventory.list.iter().find(|plugin| plugin.name == *open))
        .cloned();
    let close = if let Some(plugin) = open {
        app.name_tools(&plugin.name, &plugin.tools);
        one_plugin(ui, app, view, &plugin, &mut set)
    } else {
        let close = controls::head(
            ui,
            &format!("Инструменты: {name}"),
            if loading {
                "Список обновляется"
            } else {
                ""
            },
            None,
        );
        Frame::new().inner_margin(EDGE).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (label, skills) in [("Плагины", false), ("Навыки", true)] {
                    if controls::tab(ui, label, view.skills == skills) {
                        view.skills = skills;
                    }
                }
            });
            ui.add_space(12.0);
            if let Some(words) = Some(&view.error)
                .filter(|text| !text.is_empty())
                .or(error.as_ref())
            {
                ui.add(
                    egui::Label::new(
                        RichText::new(words)
                            .font(style::regular(12.0))
                            .color(style::LIVE_RED),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
            }
            let room = (ui.available_height() - controls::HEIGHT - 12.0).max(80.0);
            ScrollArea::vertical()
                .id_salt(("tools", view.skills))
                .auto_shrink([false, false])
                .max_height(room)
                .show(ui, |ui| {
                    if view.skills {
                        skills(ui, app, view, &inventory, &mut set);
                    } else {
                        plugins(ui, app, view, &inventory, loading, &mut set);
                    }
                });
            ui.add_space(12.0);
            if view.skills {
                if plain_button(ui, "Добавить навык") {
                    add_skill(app, view, &mut set);
                }
            } else if plain_button(ui, "Подключить плагин") {
                leave(ui, view);
            }
        });
        close
    };
    if set != before {
        app.set_toolset(&view.node, set);
    }
    close || view.done
}

fn leave(ui: &Ui, view: &mut ToolsView) {
    view.left = true;
    ui.ctx().open_url(egui::OpenUrl::new_tab(PAGE));
}

/// Строка списка: справа переключатель или кнопка, слева название с пояснением. `true` — нажали на название.
fn line(ui: &mut Ui, title: &str, about: &str, opens: bool, right: impl FnOnce(&mut Ui)) -> bool {
    let mut pressed = false;
    let size = Vec2::new(ui.available_width(), 52.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        // Место полосы прокрутки: на выключатель она не наезжает.
        ui.add_space(4.0);
        right(ui);
        let rest = Vec2::new(ui.available_width(), 52.0);
        ui.allocate_ui_with_layout(rest, Layout::left_to_right(Align::Center), |ui| {
            if opens {
                pressed = crate::app::sidebar::note_row(ui, 48.0, title, about, false);
            } else {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add_space(if about.is_empty() { 16.0 } else { 8.0 });
                    ui.add(
                        egui::Label::new(
                            RichText::new(title)
                                .font(style::medium(14.0))
                                .color(style::TEXT),
                        )
                        .truncate(),
                    );
                    if !about.is_empty() {
                        ui.add(egui::Label::new(small(about)).truncate())
                            .on_hover_text(about);
                    }
                });
            }
        });
    });
    pressed
}

fn plugins(
    ui: &mut Ui,
    app: &PolygramApp,
    view: &mut ToolsView,
    inventory: &Inventory,
    loading: bool,
    set: &mut Toolset,
) {
    if !app.takes_plugins(&view.node) {
        ui.add(egui::Label::new(small("Плагинами пользуется агент Claude Code. В настройках этого узла включите «Отвечает Claude Code».")).wrap());
        return;
    }
    if view.node == AGENT_ROOT_ID {
        ui.add(egui::Label::new(small("Плагинами Поли пользуется её помощник, и только читает: отправить или изменить он ничего не сможет.")).wrap());
        ui.add_space(4.0);
    }
    let chrome = Connection {
        name: CHROME.to_owned(),
        ready: true,
        ..Connection::default()
    };
    let known =
        |name: &String| inventory.list.iter().any(|plugin| plugin.name == *name) || name == CHROME;
    // Выданный плагин, которого в списке больше нет, можно забрать.
    let lost = connections::plugins_of(&set.plugins)
        .into_iter()
        .filter(|name| !known(name));
    let lost: Vec<_> = lost
        .map(|name| Connection {
            name,
            ready: true,
            asleep: true,
            tools: Vec::new(),
        })
        .collect();
    let (ready, login): (Vec<_>, Vec<_>) = inventory
        .list
        .iter()
        .chain(&lost)
        .partition(|plugin| plugin.ready);
    for plugin in std::iter::once(&chrome).chain(ready).chain(login) {
        let given = given_of(&set.plugins, &plugin.name);
        let mut enter = false;
        let opened = line(
            ui,
            title(&plugin.name),
            &about(plugin),
            !plugin.tools.is_empty(),
            |ui| {
                if plugin.ready {
                    let mut on = given != Given::Nothing;
                    if controls::switch(ui, &mut on, title(&plugin.name)).changed() {
                        give(
                            &mut set.plugins,
                            &plugin.name,
                            if on { Given::All } else { Given::Nothing },
                        );
                    }
                    ui.label(small(count(plugin.tools.len(), &given)));
                } else {
                    enter = plain_button(ui, "Войти");
                }
            },
        );
        if opened {
            view.plugin = Some(plugin.name.clone());
        }
        if enter {
            leave(ui, view);
        }
    }
    if inventory.list.is_empty() {
        ui.add_space(8.0);
        ui.label(small(if loading {
            "Собираем список плагинов, это несколько секунд"
        } else {
            "В Claude ещё ничего не подключено"
        }));
    }
}

fn one_plugin(
    ui: &mut Ui,
    app: &PolygramApp,
    view: &mut ToolsView,
    plugin: &Connection,
    set: &mut Toolset,
) -> bool {
    let before = given_of(&set.plugins, &plugin.name);
    let close = controls::head(
        ui,
        title(&plugin.name),
        &count(plugin.tools.len(), &before),
        None,
    );
    let (read, change): (Vec<&String>, Vec<&String>) =
        plugin.tools.iter().partition(|tool| reads(tool));
    let reading = reading(plugin);
    let mut given = before.clone();
    Frame::new().inner_margin(EDGE).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if controls::icon(ui, Lucide::ArrowLeft, "Назад к плагинам").clicked() {
                view.plugin = None;
            }
            for (label, choice) in [
                ("Все", Given::All),
                ("Только читать", reading),
                ("Ничего", Given::Nothing),
            ] {
                // Без читающих инструментов «Только читать» ничем не отличалось бы от «Ничего».
                let empty = label == "Только читать" && choice == Given::Nothing;
                if !empty && controls::tab(ui, label, given == choice) {
                    given = choice;
                }
            }
        });
        ui.add_space(8.0);
        ScrollArea::vertical()
            .id_salt(("plugin", &plugin.name))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (name, about, tools) in [
                    ("Читать", "работает сразу", read),
                    (
                        "Менять",
                        "перед действием спросит Вас, если нет автопилота",
                        change,
                    ),
                ] {
                    if tools.is_empty() {
                        continue;
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(name)
                                .font(style::semibold(14.0))
                                .color(style::TEXT),
                        );
                        ui.label(small(about));
                    });
                    for tool in tools {
                        let mut on = given.has(tool);
                        let label = RichText::new(app.tool_name(&plugin.name, tool))
                            .font(style::regular(14.0));
                        if controls::checkbox(ui, &mut on, label)
                            .on_hover_text(tool)
                            .changed()
                        {
                            let mut some: BTreeSet<String> = plugin
                                .tools
                                .iter()
                                .filter(|known| given.has(known))
                                .cloned()
                                .collect();
                            if on {
                                some.insert(tool.clone())
                            } else {
                                some.remove(tool)
                            };
                            given = match some.len() {
                                0 => Given::Nothing,
                                all if all == plugin.tools.len() => Given::All,
                                _ => Given::Some(some),
                            };
                        }
                    }
                }
            });
    });
    if given != before {
        give(&mut set.plugins, &plugin.name, given);
    }
    close
}

fn skills(
    ui: &mut Ui,
    app: &mut PolygramApp,
    view: &mut ToolsView,
    inventory: &Inventory,
    set: &mut Toolset,
) {
    let own = app.skills();
    if own.is_empty() {
        ui.add(egui::Label::new(small("Навык — это инструкция к повторяющейся работе. Агент сам оформляет в навык то, что сработало, а Вы можете добавить готовый.")).wrap());
        ui.add_space(4.0);
    }
    for (id, name, about) in own {
        let mut on = set.skills.contains(&id);
        let opened = line(ui, &name, &about, true, |ui| {
            if controls::switch(ui, &mut on, &name).changed() {
                switch(&mut set.skills, &id, on);
            }
        });
        if opened {
            app.open_note(&id);
            view.done = true;
        }
    }
    if !app.takes_plugins(&view.node) || view.node == AGENT_ROOT_ID {
        return;
    }
    for skill in &inventory.skills {
        let (name, about) = skill_words(&skill.name, &skill.about);
        let mut on = !set.skills_off.contains(&skill.name);
        line(ui, name, about, false, |ui| {
            if controls::switch(ui, &mut on, name).changed() {
                switch(&mut set.skills_off, &skill.name, !on);
            }
        });
    }
}

/// Навыки, которые Claude даёт всем, названы по-русски; остальные — как их назвал автор.
fn skill_words<'a>(name: &'a str, about: &'a str) -> (&'a str, &'a str) {
    match name {
        "docx" => ("Документы Word", "Создаёт и правит файлы .docx"),
        "xlsx" => ("Таблицы Excel", "Считает и собирает файлы .xlsx"),
        "pptx" => ("Презентации", "Готовит слайды .pptx"),
        "pdf" => ("Файлы PDF", "Читает, собирает и заполняет PDF"),
        "deep-research" => (
            "Большое исследование",
            "Ищет по многим источникам и пишет отчёт",
        ),
        _ => (name, about),
    }
}

/// Готовый навык из папки: один SKILL.md становится навыком библиотеки.
fn add_skill(app: &mut PolygramApp, view: &mut ToolsView, set: &mut Toolset) {
    let Some(path) = rfd::FileDialog::new()
        .set_title("Файл навыка SKILL.md")
        .add_filter("Навык", &["md"])
        .pick_file()
    else {
        return;
    };
    match app.import_skill(&path) {
        Ok(id) => {
            switch(&mut set.skills, &id, true);
            view.error.clear();
        }
        Err(error) => view.error = error,
    }
}

#[cfg(test)]
mod tests {
    use super::super::connections::Skill;
    use super::*;
    use crate::app::guide::Stage;
    use crate::app::mcp::commands::execute;
    use crate::app::sidebar::state::ChatWidget;
    use crate::app::test_support::test_app;

    fn card(app: &PolygramApp) -> crate::app::guide::Change {
        let widgets = app.sidebar.chats[AGENT_ROOT_ID]
            .iter()
            .rev()
            .flat_map(|message| &message.widgets);
        widgets
            .filter_map(|widget| {
                if let ChatWidget::Change(change) = widget {
                    Some((**change).clone())
                } else {
                    None
                }
            })
            .next()
            .unwrap()
    }

    #[test]
    fn poly_offers_tools_and_only_the_person_gives_them() {
        let (mut app, folder) = test_app("tools_offer");
        execute(&mut app, "create_object", json!({ "id": "a", "kind": "process", "name": "Реклама", "icon": "folder", "description": "Посты" })).unwrap();
        let plugin = |name: &str, tools: &[&str], ready| Connection {
            name: name.to_owned(),
            ready,
            asleep: false,
            tools: tools.iter().map(|tool| (*tool).to_owned()).collect(),
        };
        app.inventory_for_tests(Inventory {
            list: vec![
                plugin("claude.ai Buffer", &["list_posts", "create_post"], true),
                plugin("claude.ai Gmail", &["search_threads", "send_message"], true),
            ],
            skills: vec![Skill {
                name: "docx".to_owned(),
                about: "Word".to_owned(),
            }],
        });
        let poly = |app: &mut PolygramApp, method: &str, mut params: JsonValue| {
            params["agent_node"] = json!(AGENT_ROOT_ID);
            params["object_id"] = json!("a");
            execute(app, method, params)
        };
        let set = json!({ "plugins": [{ "name": "buffer", "tools": "all" }, { "name": "Gmail", "tools": "read" }], "skills_off": ["docx"] });
        assert!(poly(&mut app, "offer_tools", set.clone())
            .unwrap_err()
            .contains("Claude Code"));
        let mut config = app.sidebar.node_config("a");
        config.claude.enabled = true;
        app.sidebar.set_node_config("a", config);

        let known = poly(&mut app, "list_tools", json!({})).unwrap();
        assert_eq!(known["plugins"][2]["read_tools"], json!(["search_threads"]));
        let asked = poly(&mut app, "offer_tools", set.clone()).unwrap();
        assert_eq!(
            (&asked["changed"], &asked["waits_for_person"]),
            (&json!(false), &json!(true))
        );
        assert_eq!(
            app.toolset("a"),
            Toolset::default(),
            "без кнопки человека доступа нет"
        );
        let change = card(&app);
        assert_eq!(
            (change.yes(), change.no(), change.to_text.as_str()),
            ("Выдать", "Не нужно", "Buffer, Gmail (1); без навыков: docx")
        );
        app.answer_change(&change.id, true).unwrap();
        assert_eq!(card(&app).stage, Stage::Done);
        assert_eq!(
            app.sidebar.node_config("a").claude.connections,
            ["claude.ai Buffer", "claude.ai Gmail__search_threads"]
        );
        app.undo_change(&change.id).unwrap();
        assert_eq!(app.toolset("a"), Toolset::default());

        for wrong in [
            json!({ "plugins": [{ "name": "Slack", "tools": "all" }] }),
            json!({ "plugins": [{ "name": "Buffer", "only": ["pay"] }] }),
            json!({ "skills_on": ["нет"] }),
        ] {
            assert!(poly(&mut app, "offer_tools", wrong).is_err());
        }
        assert!(
            execute(
                &mut app,
                "offer_tools",
                json!({ "agent_node": "a", "object_id": "a", "plugins": [] })
            )
            .is_err(),
            "агент себе доступ не просит"
        );
        drop(app);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn tool_names_are_translated_once() {
        let (mut app, folder) = test_app("tool_names");
        let plugin = "claude.ai Buffer";
        assert_eq!(app.tool_name(plugin, "list_posts"), "List posts");
        app.name_for_tests(plugin);
        assert!(!app.learn_tool_names("другой", "{}"));
        assert!(app.learn_tool_names(
            "names",
            "```json\n{\"list_posts\": \"Смотреть посты\"}\n```"
        ));
        assert_eq!(
            (
                app.tool_name(plugin, "list_posts").as_str(),
                app.tool_name("claude.ai Gmail", "list_posts").as_str()
            ),
            ("Смотреть посты", "List posts")
        );
        drop(app);
        std::fs::remove_dir_all(folder).unwrap();
    }
}

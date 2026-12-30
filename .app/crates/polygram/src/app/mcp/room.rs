//! Комната агента: он видит и меняет только свой узел и прямых детей.
//!
//! Решение описано в `docs/DECISIONS/ADR-018-agent-rooms.md`.

use std::collections::BTreeSet;

use polygram_core::NodeKind;
use serde_json::{json, Value as JsonValue};

use crate::app::sidebar::model::AGENT_ROOT_ID;
use crate::app::sidebar::state::{ChatWidget, MessageRole};
use crate::app::PolygramApp;

/// Узел подписывает приложение: модель этих полей не видит и подменить не может.
const NODE: &str = "agent_node";
const HOP: &str = "agent_hop";
const SESSION: &str = "agent_session";

pub(super) struct Room {
    node: String,
    hop: u64,
    /// Сессия, в которой агент сейчас работает.
    session: String,
    department: bool,
    children: BTreeSet<String>,
}

fn text<'a>(params: &'a JsonValue, name: &str) -> Option<&'a str> {
    params
        .get(name)
        .and_then(JsonValue::as_str)
        .filter(|text| !text.trim().is_empty())
}

impl Room {
    /// `None` — команда человека, Поли или внешнего помощника: им видна вся карта.
    pub(super) fn of(app: &PolygramApp, params: &mut JsonValue) -> Result<Option<Self>, String> {
        let Some(fields) = params.as_object_mut() else {
            return Ok(None);
        };
        let hop = fields
            .remove(HOP)
            .and_then(|hop| hop.as_u64())
            .unwrap_or_default();
        let session = fields
            .remove(SESSION)
            .and_then(|session| session.as_str().map(str::to_owned))
            .unwrap_or_default();
        fields.remove("source_session");
        let node = match fields.remove(NODE) {
            None => return Ok(None),
            Some(JsonValue::String(node)) if node == AGENT_ROOT_ID => return Ok(None),
            Some(JsonValue::String(node)) => node,
            Some(_) => return Err("Неверный узел агента.".to_owned()),
        };
        let objects = &app.canvas.objects;
        let own = objects
            .iter()
            .find(|object| object.id == node)
            .ok_or("Узла этого агента больше нет на карте.")?;
        let children = objects
            .iter()
            .filter(|object| object.parent.as_deref() == Some(&node))
            .map(|object| object.id.clone())
            .collect();
        Ok(Some(Self {
            hop,
            session,
            department: own.kind == NodeKind::Department,
            children,
            node,
        }))
    }

    fn has(&self, id: &str) -> bool {
        id == self.node || self.children.contains(id)
    }

    fn inside(&self, params: &JsonValue, name: &str) -> Result<(), String> {
        match text(params, name) {
            Some(id) if self.has(id) => Ok(()),
            Some(id) => Err(format!(
                "«{id}» вне комнаты этого агента. Доступны он сам и его прямые дети."
            )),
            None => Err(format!("Укажите {name}.")),
        }
    }

    fn child(&self, id: &str) -> Result<(), String> {
        if self.children.contains(id) {
            return Ok(());
        }
        Err("Перемещать и удалять агент может только своих прямых детей.".to_owned())
    }

    fn writes_result(&self, app: &PolygramApp, params: &JsonValue) -> bool {
        let writes = ["value", "fact"]
            .iter()
            .any(|key| params.get(*key).is_some_and(|value| !value.is_null()))
            || params
                .get("clear")
                .and_then(JsonValue::as_array)
                .is_some_and(|names| names.iter().any(|name| name == "value" || name == "fact"));
        let entry = text(params, "object_id")
            .zip(text(params, "entry_id"))
            .and_then(|(object, entry)| app.engine.find_entry(object, entry).ok());
        writes
            && entry.is_some_and(|(_, entry)| {
                app.engine.hierarchy().object_metric(entry).direction
                    == polygram_core::Direction::Result
            })
    }

    fn attached_notes(&self, app: &PolygramApp) -> Vec<String> {
        let messages = app.sidebar.chats.get(&self.node).into_iter().flatten();
        let asked = messages.filter(|message| {
            message.role == MessageRole::User && message.session_id.as_ref() == Some(&self.session)
        });
        let notes = asked
            .flat_map(|message| &message.widgets)
            .filter_map(|widget| match widget {
                ChatWidget::Note {
                    id, quote: false, ..
                } => Some(id.clone()),
                _ => None,
            });
        let skills = self
            .children
            .iter()
            .chain([&self.node])
            .flat_map(|node| app.skills_of(node));
        notes.chain(skills).collect()
    }

    fn not_outside(&self, app: &PolygramApp) -> Result<(), String> {
        if app
            .sidebar
            .session(&self.node, &self.session)
            .is_some_and(|session| session.outside)
        {
            return Err(
                "Эту задачу дал внешний помощник, поэтому здесь можно только читать.".to_owned(),
            );
        }
        Ok(())
    }

    /// Проверяет команду и подписывает её узлом агента. Незнакомая команда запрещена.
    pub(super) fn check(
        &self,
        app: &PolygramApp,
        method: &str,
        params: &mut JsonValue,
    ) -> Result<(), String> {
        match method {
            "get_workspace" | "get_action_result" | "save_workspace" | "list_sources" | "get_source" | "add_source"
            | "refresh_source" | "authorize_source" | "get_google_oauth_status" => Ok(()),
            "send_message" => {
                params["source_id"] = json!(self.node);
                params["source_session"] = json!(self.session);
                if params.get("hop").is_none() {
                    params["hop"] = json!(self.hop + 1);
                }
                Ok(())
            }
            "mark_result" => {
                params["source_id"] = json!(self.node);
                params["source_session"] = json!(self.session);
                self.inside(params, "object_id")
            }
            "request_secret" => {
                params["target_id"] = json!(self.node);
                Ok(())
            }
            "find_notes" | "read_note" | "write_note" => {
                params[super::notes::VISIBLE] = self.children.iter().chain([&self.node]).cloned().collect();
                // Приложенную заметку и подключённый навык агент читает, но не меняет.
                params[super::notes::ATTACHED] = json!(if method == "read_note" { self.attached_notes(app) } else { Vec::new() });
                if method == "write_note" {
                    self.not_outside(app)?;
                    if text(params, "object_id").is_none() {
                        params["object_id"] = json!(self.node);
                    }
                }
                if text(params, "object_id").is_some() { self.inside(params, "object_id") } else { Ok(()) }
            }
            "remember" | "save_skill" => {
                self.not_outside(app)?;
                if text(params, "object_id").is_none() {
                    params["object_id"] = json!(self.node);
                }
                self.inside(params, "object_id")
            }
            "create_image" => {
                self.not_outside(app)?;
                params["object_id"] = json!(self.node);
                Ok(())
            }
            "get_execution_status" if text(params, "object_id").is_none() => {
                params["object_id"] = json!(self.node);
                Ok(())
            }
            // Свою работу агент сдаёт отметкой: так её подтверждают доказательством и принимают.
            "update_metric" if self.writes_result(app, params) => {
                Err("Число в Результате появляется после приёма работы. Отметь ответ через mark_result и приложи доказательство.".to_owned())
            }
            "get_execution_status" | "control_execution" | "set_description" | "focus_object" | "add_metric"
            | "update_metric" | "delete_metric" | "rename_object" | "set_object_icon"
            | "bind_source_metric" => self.inside(params, "object_id"),
            "configure_node" => {
                self.not_outside(app)?;
                self.inside(params, "object_id")?;
                // Себе прав не добавляют: сотрудника нанимает тот, кто выше.
                if ["entity", "access", "plugins"].iter().any(|name| params.get(*name).is_some_and(|value| !value.is_null())) {
                    self.child(text(params, "object_id").unwrap_or_default()).map_err(|_| "Исполнителя, доступ и плагины агент задаёт только своим прямым детям.".to_owned())?;
                }
                params[super::commands::nodes::GIVER] = json!(self.node);
                Ok(())
            }
            "connect_metrics" | "disconnect_metrics" => {
                self.inside(params, "from_object")?;
                self.inside(params, "to_object")
            }
            "create_object" => {
                if !self.department {
                    return Err("Новые узлы создаёт Отдел.".to_owned());
                }
                match text(params, "parent_id") {
                    None => params["parent_id"] = json!(self.node),
                    Some(parent) if parent == self.node => {}
                    Some(_) => return Err("Отдел создаёт узлы только внутри себя.".to_owned()),
                }
                Ok(())
            }
            "move_object" => {
                self.child(text(params, "object_id").unwrap_or_default())?;
                if text(params, "parent_id").is_none() {
                    params["parent_id"] = json!(self.node);
                }
                self.inside(params, "parent_id")
            }
            "arrange_objects" => {
                if text(params, "parent_id").is_none() {
                    params["parent_id"] = json!(self.node);
                }
                self.inside(params, "parent_id")
            }
            "delete_objects" => {
                let ids = params.get("object_ids").and_then(JsonValue::as_array).ok_or("Укажите object_ids.")?;
                ids.iter().try_for_each(|id| self.child(id.as_str().unwrap_or_default()))
            }
            "update_source" | "delete_source" => {
                let source = text(params, "source_id").and_then(|id| app.sources.registry().get(id));
                let foreign = source
                    .into_iter()
                    .flat_map(|source| &source.metrics)
                    .flat_map(|metric| &metric.bindings)
                    .any(|binding| !self.has(&binding.object));
                if foreign {
                    return Err("Это подключение нужно и другим узлам. Его меняет человек или Поли.".to_owned());
                }
                Ok(())
            }
            _ => Err("Это действие доступно только человеку и Поли.".to_owned()),
        }
    }

    /// Убирает из ответа всё, что вне комнаты.
    pub(super) fn trim(&self, app: &PolygramApp, method: &str, result: &mut JsonValue) {
        self.hide_bindings(result);
        for status in [&["processes"][..], &["status", "processes"]] {
            let list = status
                .iter()
                .try_fold(&mut *result, |value, name| value.get_mut(name));
            if let Some(list) = list.and_then(JsonValue::as_array_mut) {
                list.retain(|process| {
                    process["process_id"]
                        .as_str()
                        .is_some_and(|id| self.has(id))
                });
            }
        }
        if method != "get_workspace" {
            return;
        }
        let is = |value: &JsonValue, test: &dyn Fn(&str) -> bool| value.as_str().is_some_and(test);
        let keep = |list: &mut JsonValue, test: &dyn Fn(&JsonValue) -> bool| {
            if let Some(items) = list.as_array_mut() {
                items.retain(|item| test(item));
            }
        };
        keep(&mut result["objects"], &|object| {
            is(&object["id"], &|id| self.has(id))
        });
        // Связь с соседом видна только тому, кого она касается.
        keep(&mut result["edges"], &|edge| {
            let (from, to) = (&edge["from_object"], &edge["to_object"]);
            is(from, &|id| id == self.node)
                || is(to, &|id| id == self.node)
                || is(from, &|id| self.has(id)) && is(to, &|id| self.has(id))
        });
        keep(&mut result["sources"], &|source| {
            source["metrics"].as_array().is_some_and(|metrics| {
                metrics.iter().any(|metric| {
                    metric["bindings"]
                        .as_array()
                        .is_some_and(|list| !list.is_empty())
                })
            })
        });
        let recipients = app.allowed_message_targets(&self.node);
        result["agent_id"] = json!(self.node);
        result["recipients"] = recipients
            .iter()
            .map(|target| json!({ "id": target.id, "name": target.name }))
            .collect();
        result["execution"] = app.execution_status(Some(&self.node));
    }

    fn hide_bindings(&self, value: &mut JsonValue) {
        match value {
            JsonValue::Array(items) => items.iter_mut().for_each(|item| self.hide_bindings(item)),
            JsonValue::Object(fields) => {
                if let Some(JsonValue::Array(bindings)) = fields.get_mut("bindings") {
                    bindings.retain(|binding| {
                        binding["object"].as_str().is_some_and(|id| self.has(id))
                    });
                }
                fields
                    .values_mut()
                    .for_each(|item| self.hide_bindings(item));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use polygram_core::Command;

    use super::super::commands::execute;
    use super::*;
    use crate::app::test_support::test_app;

    /// Отдел «Маркетинг» с Процессом и дочерним Отделом, внутри которого свой Процесс, и чужой Отдел с Процессом.
    fn company(name: &str) -> (PolygramApp, std::path::PathBuf) {
        let (mut app, directory) = test_app(name);
        for (index, (id, kind, parent)) in [
            ("marketing", NodeKind::Department, None),
            ("youtube", NodeKind::Process, Some("marketing")),
            ("ads", NodeKind::Department, Some("marketing")),
            ("banner", NodeKind::Process, Some("ads")),
            ("dev", NodeKind::Department, None),
            ("app", NodeKind::Process, Some("dev")),
        ]
        .into_iter()
        .enumerate()
        {
            app.apply_cmd(Command::AddObject {
                id: Some(id.to_owned()),
                name: id.to_owned(),
                kind,
                author: None,
                at: Some([index as i32 * 40, 0]),
                parent: parent.map(str::to_owned),
                direction: None,
                icon: None,
                description: None,
            });
        }
        (app, directory)
    }

    fn ask(
        app: &mut PolygramApp,
        node: &str,
        method: &str,
        mut params: JsonValue,
    ) -> Result<JsonValue, String> {
        params[NODE] = json!(node);
        execute(app, method, params)
    }

    fn ids(list: &JsonValue) -> BTreeSet<&str> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn an_agent_sees_only_itself_and_its_children() {
        let (mut app, directory) = company("room_view");
        let seen = ask(&mut app, "marketing", "get_workspace", json!({})).unwrap();
        assert_eq!(
            ids(&seen["objects"]),
            BTreeSet::from(["marketing", "youtube", "ads"])
        );
        assert_eq!(ids(&seen["recipients"]), BTreeSet::from(["youtube", "ads"]));
        let seen = ask(&mut app, "youtube", "get_workspace", json!({})).unwrap();
        assert_eq!(ids(&seen["objects"]), BTreeSet::from(["youtube"]));
        assert_eq!(ids(&seen["recipients"]), BTreeSet::from(["marketing"]));
        for whole in [json!({}), json!({ "agent_node": "agent-poly" })] {
            assert_eq!(
                execute(&mut app, "get_workspace", whole).unwrap()["objects"]
                    .as_array()
                    .unwrap()
                    .len(),
                6
            );
        }
        assert!(ask(&mut app, "gone", "get_workspace", json!({})).is_err());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn an_agent_changes_nothing_outside_of_its_room() {
        let (mut app, directory) = company("room_changes");
        for (method, params) in [
            (
                "rename_object",
                json!({ "object_id": "dev", "name": "Чужое" }),
            ),
            (
                "rename_object",
                json!({ "object_id": "banner", "name": "Внук" }),
            ),
            (
                "create_object",
                json!({ "name": "Новый", "kind": "process", "parent_id": "dev" }),
            ),
            (
                "move_object",
                json!({ "object_id": "youtube", "parent_id": "dev" }),
            ),
            ("move_object", json!({ "object_id": "marketing" })),
            (
                "delete_objects",
                json!({ "object_ids": ["youtube", "app"] }),
            ),
            (
                "mark_result",
                json!({ "object_id": "app", "source_id": "agent-poly" }),
            ),
            (
                "send_message",
                json!({ "target_id": "app", "text": "Привет", "source_id": "dev" }),
            ),
            (
                "configure_model",
                json!({ "capability": "text", "provider": "gemini", "model": "x" }),
            ),
            ("account_message", json!({})),
        ] {
            assert!(
                ask(&mut app, "marketing", method, params.clone()).is_err(),
                "{method} {params}"
            );
        }
        ask(
            &mut app,
            "marketing",
            "rename_object",
            json!({ "object_id": "youtube", "name": "Видео" }),
        )
        .unwrap();
        let foreign = app.sidebar.notes.add("app", "Чужая", "секрет соседа");
        let mine = ask(
            &mut app,
            "marketing",
            "write_note",
            json!({ "title": "План", "text": "Первый шаг" }),
        )
        .unwrap();
        let find = json!({ "query": "", "visible_nodes": ["app"] });
        let found = ask(&mut app, "marketing", "find_notes", find).unwrap();
        assert_eq!(
            (&found["total"], &found["notes"][0]["note_id"]),
            (&json!(1), &mine["note_id"])
        );
        for (method, params) in [
            ("read_note", json!({ "note_id": foreign })),
            ("read_note", json!({ "title": "Чужая" })),
            ("write_note", json!({ "note_id": foreign, "text": "x" })),
            // Удаляет только Поли по просьбе человека.
            ("delete_note", json!({ "title": "План" })),
            (
                "write_note",
                json!({ "title": "Новая", "text": "x", "object_id": "app" }),
            ),
            // Совпавшее название не затирает готовый текст.
            ("write_note", json!({ "title": "план", "text": "x" })),
        ] {
            assert!(
                ask(&mut app, "marketing", method, params.clone()).is_err(),
                "{method} {params}"
            );
        }
        ask(
            &mut app,
            "marketing",
            "write_note",
            json!({ "title": "План", "text": "Второй", "append": true }),
        )
        .unwrap();
        let read = ask(
            &mut app,
            "marketing",
            "read_note",
            json!({ "title": "план" }),
        )
        .unwrap();
        assert_eq!(read["text"], "Первый шаг\n\nВторой");
        // Сообщение подписано самим агентом, а не тем, кем он назвался.
        ask(
            &mut app,
            "marketing",
            "send_message",
            json!({ "target_id": "youtube", "text": "Сними видео", "source_id": "dev" }),
        )
        .unwrap();
        assert_eq!(
            app.sidebar.chats["youtube"]
                .last()
                .unwrap()
                .source_id
                .as_deref(),
            Some("marketing")
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// Отдел сам строит себя: Отделы, Процессы, Показатели и Связи. Удаление подтверждает человек.
    #[test]
    fn a_department_builds_and_removes_what_is_inside() {
        let (mut app, directory) = company("room_builds");
        let confirm = |app: &mut PolygramApp, asked: JsonValue, yes: bool| {
            assert_eq!(asked["status"], "pending", "{asked}");
            crate::app::actions::resolve_confirmation(app, yes);
            ask(
                app,
                "marketing",
                "get_action_result",
                json!({ "action_id": asked["action_id"] }),
            )
            .unwrap()["status"]
                .clone()
        };
        let mut create = |app: &mut PolygramApp, name: &str, kind: &str| {
            let params =
                json!({ "name": name, "kind": kind, "icon": "box", "description": "Проба" });
            let made = ask(app, "marketing", "create_object", params).unwrap();
            assert_eq!(made["parent_id"], "marketing");
            made["id"].as_str().unwrap().to_owned()
        };
        let (section, from, to) = (
            create(&mut app, "Посты", "department"),
            create(&mut app, "Текст", "process"),
            create(&mut app, "Выпуск", "process"),
        );
        for (object, direction) in [(&from, "result"), (&to, "request")] {
            let params = json!({ "object_id": object, "name": "Статья", "kind": "number", "direction": direction, "description": "Готовый текст" });
            ask(&mut app, "marketing", "add_metric", params).unwrap();
        }
        let link = json!({ "from_object": from, "from_entry": "Статья", "to_object": to, "to_entry": "Статья" });
        ask(&mut app, "marketing", "connect_metrics", link.clone()).unwrap();
        let seen = ask(&mut app, "marketing", "get_workspace", json!({})).unwrap();
        assert!(ids(&seen["objects"]).is_superset(&BTreeSet::from([section.as_str(), &from, &to])));
        assert_eq!(seen["edges"].as_array().unwrap().len(), 1);

        ask(&mut app, "marketing", "disconnect_metrics", link).unwrap();
        assert!(
            ask(&mut app, "marketing", "get_workspace", json!({})).unwrap()["edges"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let metric = json!({ "object_id": from, "entry_id": "Статья" });
        let asked = ask(&mut app, "marketing", "delete_metric", metric.clone()).unwrap();
        assert_eq!(confirm(&mut app, asked, false), "cancelled");
        assert!(app.engine.find_entry(&from, "Статья").is_ok());
        let asked = ask(&mut app, "marketing", "delete_metric", metric).unwrap();
        assert_eq!(confirm(&mut app, asked, true), "completed");
        assert!(app.engine.find_entry(&from, "Статья").is_err());
        let asked = ask(
            &mut app,
            "marketing",
            "delete_objects",
            json!({ "object_ids": [section, from, to] }),
        )
        .unwrap();
        assert_eq!(confirm(&mut app, asked, true), "completed");
        let seen = ask(&mut app, "marketing", "get_workspace", json!({})).unwrap();
        assert_eq!(
            ids(&seen["objects"]),
            BTreeSet::from(["marketing", "youtube", "ads"])
        );

        // Процесс узлов не создаёт, а чужое Отдел не строит и не удаляет.
        let new =
            json!({ "name": "Новый", "kind": "process", "icon": "box", "description": "Проба" });
        assert!(ask(&mut app, "youtube", "create_object", new).is_err());
        assert!(ask(
            &mut app,
            "marketing",
            "delete_metric",
            json!({ "object_id": "app", "entry_id": "Статья" })
        )
        .is_err());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

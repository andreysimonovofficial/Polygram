//! Сущности узлов, контекст агента и разрешённая межузловая маршрутизация.

use std::collections::BTreeSet;

use polygram_core::{Direction, EntryIx, Hierarchy, NodeKind, ObjectGeom, StatusCode};

use super::claude::ClaudeAccess;
use super::id::unique_id;
use super::persistence;
use super::sidebar::model::{SidebarTarget, SidebarTargetKind, AGENT_ROOT_ID};
use super::sidebar::result_report::with_unit;
use super::sidebar::sessions::{Answer, SessionInitiator, SessionLink, SessionStatus, ANSWER};
use super::sidebar::state::{ChatWidget, MessageRole, NodeEntityKind};
use super::PolygramApp;

mod rules;
pub(crate) use rules::*;
mod delivery;
pub(crate) use delivery::*;

pub(crate) const MAX_MESSAGE_HOPS: u8 = 4;
/// Сколько ответов подряд агент разбирает, пока человек молчит.
const MAX_ANSWERS: usize = 12;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SupervisorChild {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub status: String,
    /// Внутри есть Процесс не на паузе с неудовлетворённым Запросом.
    pub waiting: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RoutedMessage {
    pub event_id: String,
    pub target_id: String,
    pub reply_queued: bool,
    /// Фактическая ошибка запуска ответа, если сообщение доставлено, но модель не стартовала.
    pub reply_error: Option<String>,
}

impl PolygramApp {
    /// Краткая панель прямых детей Отдела с агрегированными статусами их Процессов.
    pub(crate) fn supervisor_children(&self, department_id: &str) -> Vec<SupervisorChild> {
        let objects = self.engine.geometry().objects;
        objects
            .iter()
            .filter(|object| {
                matches!(object.kind, NodeKind::Department | NodeKind::Process)
                    && object.parent.as_deref() == Some(department_id)
            })
            .map(|object| SupervisorChild {
                id: object.id.clone(),
                name: object.name.clone(),
                kind: object.kind,
                status: self.object_status(object, &objects),
                waiting: self.object_waits(object, &objects),
            })
            .collect()
    }

    /// Допустимые получатели: Отдел → дети/родитель, Процесс → потребитель/родитель.
    pub(crate) fn allowed_message_targets(&self, source_id: &str) -> Vec<SidebarTarget> {
        let objects = self.engine.geometry().objects;
        if source_id == AGENT_ROOT_ID {
            return objects
                .iter()
                .filter_map(SidebarTarget::from_object)
                .collect();
        }
        let Some(source) = objects.iter().find(|object| {
            object.id == source_id
                && matches!(object.kind, NodeKind::Department | NodeKind::Process)
        }) else {
            return Vec::new();
        };
        let mut ids = BTreeSet::new();
        if let Some(parent) = source.parent.as_deref() {
            ids.insert(parent.to_owned());
        }
        if source.kind == NodeKind::Department {
            // Процесс, который Отдел выполняет сам, вернул бы задачу ему же.
            ids.extend(
                objects
                    .iter()
                    .filter(|object| {
                        matches!(object.kind, NodeKind::Department | NodeKind::Process)
                            && object.parent.as_deref() == Some(source_id)
                            && self.executor_of(&object.id).is_none()
                    })
                    .map(|object| object.id.clone()),
            );
        } else {
            let hierarchy = self.engine.hierarchy();
            for edge_ix in hierarchy.live_edges() {
                let edge = hierarchy.edge(edge_ix);
                if entry_owner(hierarchy, edge.from) == source_id {
                    let target = entry_owner(hierarchy, edge.to);
                    if target != source_id {
                        ids.insert(target);
                    }
                }
            }
        }
        objects
            .iter()
            .filter(|object| ids.contains(&object.id))
            .filter_map(SidebarTarget::from_object)
            .collect()
    }
}

fn push_lines(prompt: &mut String, lines: &[String]) {
    if lines.is_empty() {
        prompt.push_str("- Нет\n");
    } else {
        for line in lines {
            prompt.push_str(&format!("- {line}\n"));
        }
    }
}

fn object_is_within(objects: &[ObjectGeom], object: &ObjectGeom, ancestor_id: &str) -> bool {
    if object.id == ancestor_id {
        return true;
    }
    let mut visited = BTreeSet::new();
    let mut parent = object.parent.as_deref();
    while let Some(id) = parent {
        if id == ancestor_id {
            return true;
        }
        if !visited.insert(id.to_owned()) {
            return false;
        }
        parent = objects
            .iter()
            .find(|candidate| candidate.id == id)
            .and_then(|candidate| candidate.parent.as_deref());
    }
    false
}

fn object_name<'a>(objects: &'a [ObjectGeom], id: &'a str) -> &'a str {
    objects
        .iter()
        .find(|object| object.id == id)
        .map(|object| object.name.as_str())
        .unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use polygram_core::{Command, Direction, MetricKind, MetricValue};

    use super::super::sidebar::state::{ChatAction, ChatActionKind, MessageRole, NodeAgentConfig};
    use super::*;

    fn app_with_nodes(name: &str) -> (PolygramApp, std::path::PathBuf) {
        let (mut app, directory) = crate::app::test_support::test_app(name);
        for (id, node_name, kind, parent) in [
            ("1", "Производство", NodeKind::Department, None),
            ("205", "Добыча", NodeKind::Process, Some("1")),
            ("206", "Упаковка", NodeKind::Process, Some("1")),
            ("207", "Посторонний", NodeKind::Process, None),
        ] {
            app.apply_cmd(Command::AddObject {
                id: Some(id.to_owned()),
                name: node_name.to_owned(),
                kind,
                author: None,
                at: None,
                parent: parent.map(str::to_owned),
                direction: None,
                icon: None,
                description: None,
            });
        }
        app.sidebar.node_configs.clear();
        app.apply_cmd(Command::SetObjectDescription {
            object: "205".to_owned(),
            description: "Добывает кристаллы и передаёт их Упаковке".to_owned(),
        });
        (app, directory)
    }

    fn connect_processes(app: &mut PolygramApp) {
        app.apply_batch(vec![
            Command::AddMetricDef {
                id: Some("crystal".to_owned()),
                name: "Кристаллы".to_owned(),
                kind: MetricKind::Number,
                unit: "шт.".to_owned(),
                api: None,
            },
            Command::AddMetricEntry {
                object: "205".to_owned(),
                dir: Direction::Result,
                id: Some("crystal".to_owned()),
                metric_def: "crystal".to_owned(),
                name: "Кристаллы".to_owned(),
                value: MetricValue::Number(1.0),
                required: MetricValue::Null,
                max: None,
                fact: MetricValue::Null,
            },
            Command::AddMetricEntry {
                object: "206".to_owned(),
                dir: Direction::Request,
                id: Some("crystal".to_owned()),
                metric_def: "crystal".to_owned(),
                name: "Кристаллы".to_owned(),
                value: MetricValue::Null,
                required: MetricValue::Number(1.0),
                max: None,
                fact: MetricValue::Null,
            },
            Command::Connect {
                from_object: "205".to_owned(),
                from_entry: "crystal".to_owned(),
                to_object: "206".to_owned(),
                to_entry: "crystal".to_owned(),
                throughput: 100.0,
            },
        ]);
    }

    #[test]
    fn department_forward_preserves_evidence_but_not_secrets_or_actions() {
        let (mut app, directory) = app_with_nodes("node_forward_evidence");
        app.sidebar.set_node_config(
            "206",
            NodeAgentConfig {
                entity: NodeEntityKind::Human,
                model: String::new(),
                ..Default::default()
            },
        );
        app.sidebar.append_widget_message_once(
            "1",
            MessageRole::Agent,
            "Результат готов".to_owned(),
            "source-message".to_owned(),
            vec![
                ChatWidget::Status {
                    text: "Готово".to_owned(),
                },
                ChatWidget::Image {
                    title: "Кристалл".to_owned(),
                    path: "crystal.png".to_owned(),
                    alt: "Кристалл".to_owned(),
                },
                ChatWidget::Comparison {
                    title: "Сравнение".to_owned(),
                    before_path: "before.png".to_owned(),
                    after_path: "after.png".to_owned(),
                },
                ChatWidget::File {
                    title: "Артефакт".to_owned(),
                    path: "artifact.png".to_owned(),
                    open_label: "Открыть".to_owned(),
                },
                ChatWidget::Secret {
                    title: "Секрет".to_owned(),
                    provider: "gemini".to_owned(),
                    configured: false,
                },
                ChatWidget::Actions {
                    actions: vec![ChatAction {
                        id: "danger".to_owned(),
                        label: "Не передавать".to_owned(),
                        kind: ChatActionKind::OpenPath {
                            path: "danger".to_owned(),
                        },
                    }],
                },
            ],
        );

        let routed = app
            .forward_message_to("1", 0, "206")
            .expect("department can write to child");
        assert!(!routed.reply_queued);
        let messages = &app.sidebar.chats["206"];
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].source_id.as_deref(), Some("1"));
        assert_eq!(messages[0].widgets.len(), 4);
        assert!(messages[0].widgets.iter().all(|widget| !matches!(
            widget,
            ChatWidget::Secret { .. } | ChatWidget::Actions { .. }
        )));
        assert!(app.sidebar.awaiting_human_reply("206"));
        assert!(!app.voice.text_request_active());

        drop(app);
        std::fs::remove_dir_all(directory).expect("remove forward test directory");
    }

    #[test]
    fn process_route_requires_result_edge_and_context_contains_real_topology() {
        let (mut app, directory) = app_with_nodes("node_process_route");
        connect_processes(&mut app);
        app.sidebar.set_node_config(
            "206",
            NodeAgentConfig {
                entity: NodeEntityKind::Human,
                model: String::new(),
                ..Default::default()
            },
        );
        let recipients = app.allowed_message_targets("205");
        let ids: BTreeSet<&str> = recipients.iter().map(|target| target.id.as_str()).collect();
        assert_eq!(ids, BTreeSet::from(["1", "206"]));
        assert!(app
            .route_node_message("205", None, "207", "Нельзя".to_owned(), Vec::new(), 0, None)
            .is_err());
        assert!(app
            .route_node_message(
                "205",
                None,
                "206",
                "Принято".to_owned(),
                Vec::new(),
                0,
                None
            )
            .is_ok());
        assert!(app
            .route_node_message("205", None, "206", "Цикл".to_owned(), Vec::new(), 5, None)
            .is_err());

        let objects = app.engine.geometry().objects;
        let target = SidebarTarget::resolve(&objects, Some("205"));
        let prompt = app
            .node_system_instruction(&target, None)
            .expect("node prompt");
        for expected in [
            "Добывает кристаллы",
            "Кристаллы",
            "нужно",
            "Упаковка #206",
            "ИСХОДЯЩИЕ СВЯЗИ",
            "РАЗРЕШЁННЫЕ ПОЛУЧАТЕЛИ",
        ] {
            assert!(prompt.contains(expected), "missing {expected}: {prompt}");
        }

        drop(app);
        std::fs::remove_dir_all(directory).expect("remove route test directory");
    }

    #[test]
    fn supervisor_statuses_cover_direct_children() {
        let (mut app, directory) = app_with_nodes("node_supervisor_status");
        connect_processes(&mut app);
        let children = app.supervisor_children("1");
        assert_eq!(children.len(), 2);
        assert_eq!(children[0].id, "205");
        assert_eq!(children[1].id, "206");
        assert!(children
            .iter()
            .all(|child| child.status != "Нет показателей"));
        let waiting = |app: &PolygramApp| -> Vec<bool> {
            app.supervisor_children("1")
                .iter()
                .map(|child| child.waiting)
                .collect()
        };
        assert_eq!(
            waiting(&app),
            [false, false],
            "Запрос Упаковки удовлетворён"
        );
        app.apply_cmd(Command::AddMetricEntry {
            object: "206".to_owned(),
            dir: Direction::Request,
            id: Some("box".to_owned()),
            metric_def: "crystal".to_owned(),
            name: "Коробки".to_owned(),
            value: MetricValue::Null,
            required: MetricValue::Number(5.0),
            max: None,
            fact: MetricValue::Null,
        });
        assert_eq!(waiting(&app), [false, true]);
        // На паузе Процесс серый, а не ожидающий.
        app.runs.pause_for_tests("206");
        assert_eq!(waiting(&app), [false, false]);

        drop(app);
        std::fs::remove_dir_all(directory).expect("remove supervisor test directory");
    }
}

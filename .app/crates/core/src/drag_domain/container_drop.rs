//! Расчёт команд при дропе контейнера (Запрос/Результат).

use crate::command::Command;
use crate::geometry::{Geometry, ObjectGeom};
use crate::types::{ContainerDirection, NodeKind};
use crate::drag_domain::free_cell::opposite_dir;
use crate::MetricValue;

/// Результат расчёта команд при дропе контейнера.
pub struct ContainerDropResult {
    pub commands: Vec<Command>,
    pub final_cell: (i32, i32),
    pub reparent_dept: Option<String>,
}

/// Рассчитать команды при дропе контейнера (Запрос/Результат).
/// Создаёт Процесс (если цель не процесс), копирует показатели контейнера в контейнер целевого объекта с противоположным направлением, связывает показатели.
pub fn compute_container_drop(
    geometry: &Geometry,
    dragged_id: &str,
    dragged_dir: ContainerDirection,
    start_cell: (i32, i32),
    drop_cell: (i32, i32),
    over_dept: Option<&str>,
    _dragged_size: (i32, i32),
    target: Option<&ObjectGeom>,
) -> ContainerDropResult {
    let target_dir = opposite_dir(dragged_dir);
    let existing_ids: Vec<String> = geometry.objects.iter().map(|o| o.id.clone()).collect();
    let process_id = crate::id_allocator::allocate_id(&existing_ids);

    // Данные dragged-контейнера.
    let dragged_obj = geometry.objects.iter().find(|o| o.id == dragged_id).unwrap();
    let source_entries = match dragged_dir {
        ContainerDirection::Request => &dragged_obj.requests,
        ContainerDirection::Result => &dragged_obj.results,
    };

    // Контейнер без показателей — отмена.
    if source_entries.is_empty() {
        return ContainerDropResult {
            commands: Vec::new(),
            final_cell: start_cell,
            reparent_dept: None,
        };
    }

    let final_cell = drop_cell;

    let mut commands: Vec<Command> = Vec::new();
    let target_object_id: String;

    // Определяем целевой объект для копирования показателей.
    match target {
        Some(t) if t.kind == NodeKind::Process => {
            // Цель — процесс: не создаём новый процесс, копируем показатели в его контейнер.
            target_object_id = t.id.clone();
        }
        _ if over_dept.is_some() => {
            // Над отделом: создаём новый процесс.
            commands.push(Command::AddObject {
                id: Some(process_id.clone()),
                name: format!("Процесс {}", process_id),
                kind: NodeKind::Process,
                at: Some([final_cell.0, final_cell.1]),
                parent: None,
                direction: None,
                icon: None,
                description: None,
                author: None,
            });
            target_object_id = process_id.clone();

            // Привязываем родителя Отдел к новому Процессу.
            if let Some(dept_id) = over_dept {
                if geometry.objects.iter().any(|o| o.id == dept_id && o.kind == NodeKind::Department) {
                    commands.push(Command::SetObjectParent {
                        object: dept_id.to_owned(),
                        parent: Some(process_id.clone()),
                    });
                }
            }
        }
        _ if target.is_none() => {
            // Свободное место: создаём новый процесс.
            commands.push(Command::AddObject {
                id: Some(process_id.clone()),
                name: format!("Процесс {}", process_id),
                kind: NodeKind::Process,
                at: Some([final_cell.0, final_cell.1]),
                parent: None,
                direction: None,
                icon: None,
                description: None,
                author: None,
            });
            target_object_id = process_id.clone();
        }
        _ => {
            // Иная цель (контейнер, показатель, иное) — отмена.
            return ContainerDropResult {
                commands: Vec::new(),
                final_cell: start_cell,
                reparent_dept: None,
            };
        }
    }

    let existing_target_entries = target
        .filter(|t| t.id == target_object_id)
        .map(|t| match target_dir {
            ContainerDirection::Request => &t.requests,
            ContainerDirection::Result => &t.results,
        });
    let mut target_entry_names: Vec<String> = existing_target_entries
        .into_iter()
        .flatten()
        .map(|entry| entry.name.clone())
        .collect();

    // Копируем показатели контейнера в контейнер целевого объекта с противоположным направлением.
    for entry in source_entries {
        let target_entry = target
            .filter(|t| t.id == target_object_id)
            .and_then(|t| match target_dir {
                ContainerDirection::Request => &t.requests,
                ContainerDirection::Result => &t.results,
            }
            .iter()
            .find(|target_entry| target_entry.name == entry.name));

        if !target_entry_names.iter().any(|name| name == &entry.name) {
            commands.push(Command::AddMetricEntry {
                object: target_object_id.clone(),
                dir: target_dir.into_direction(),
                id: Some(entry.name.clone()),
                metric_def: entry.name.clone(),
                name: entry.title.clone(),
                value: MetricValue::Null,
                required: MetricValue::Null,
                max: None,
                fact: MetricValue::Null,
            });
            target_entry_names.push(entry.name.clone());
        }

        let (from_object, to_object) = match dragged_dir {
            ContainerDirection::Request => (target_object_id.as_str(), dragged_id),
            ContainerDirection::Result => (dragged_id, target_object_id.as_str()),
        };
        let connection_exists = target_entry.map_or(false, |target_entry| {
            geometry.edges.iter().any(|edge| match dragged_dir {
                ContainerDirection::Request => {
                    edge.from == target_entry.ix && edge.to == entry.ix
                }
                ContainerDirection::Result => {
                    edge.from == entry.ix && edge.to == target_entry.ix
                }
            })
        });
        if !connection_exists {
            commands.push(Command::Connect {
                from_object: from_object.to_owned(),
                from_entry: entry.name.clone(),
                to_object: to_object.to_owned(),
                to_entry: entry.name.clone(),
                throughput: 100.0,
            });
        }
    }

    ContainerDropResult {
        commands,
        final_cell,
        reparent_dept: over_dept.map(|s| s.to_owned()),
    }
}

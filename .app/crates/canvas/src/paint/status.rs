//! Независимые флаги ожидания и избытка и агрегация статусов.

use std::collections::HashMap;

use polygram_core::geometry::{EntryGeom, ObjectGeom};
use polygram_core::types::NodeKind;
use polygram_core::{DynamicState, StatusCode};

/// Визуальные состояния, которые должны отображаться одновременно.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatusFlags {
    /// Есть ожидание или незавершённое выполнение.
    pub waiting: bool,
    /// Есть избыток.
    pub surplus: bool,
}

impl StatusFlags {
    /// Объединить состояния без взаимного подавления.
    pub fn merge(self, other: Self) -> Self {
        Self {
            waiting: self.waiting || other.waiting,
            surplus: self.surplus || other.surplus,
        }
    }

    /// Собрать состояния записей одного контейнера.
    pub fn from_entries(entries: &[EntryGeom], dynamic: &DynamicState) -> Self {
        entries.iter().fold(Self::default(), |flags, entry| {
            flags.merge(Self::from_status(status_at(entry.ix, dynamic)))
        })
    }

    /// Собрать состояния обоих контейнеров процесса.
    pub fn from_object(object: &ObjectGeom, dynamic: &DynamicState) -> Self {
        Self::from_entries(&object.requests, dynamic)
            .merge(Self::from_entries(&object.results, dynamic))
    }

    /// Собрать состояния всех вложенных процессов и подотделов.
    pub fn from_department(
        objects: &[ObjectGeom],
        dynamic: &DynamicState,
        department: &ObjectGeom,
    ) -> Self {
        let mut children: HashMap<&str, Vec<&ObjectGeom>> = HashMap::new();
        for object in objects {
            if let Some(parent) = &object.parent {
                children.entry(parent.as_str()).or_default().push(object);
            }
        }

        let mut flags = Self::default();
        let mut stack: Vec<&ObjectGeom> = children
            .get(department.id.as_str())
            .cloned()
            .unwrap_or_default();
        while let Some(current) = stack.pop() {
            if current.kind == NodeKind::Process {
                flags = flags.merge(Self::from_object(current, dynamic));
            }
            if current.kind == NodeKind::Department {
                stack.extend(
                    children
                        .get(current.id.as_str())
                        .cloned()
                        .unwrap_or_default(),
                );
            }
        }
        flags
    }

    fn from_status(status: StatusCode) -> Self {
        Self {
            waiting: matches!(status, StatusCode::Expected | StatusCode::InProgress),
            surplus: status == StatusCode::Surplus,
        }
    }
}

fn status_at(ix: u32, dynamic: &DynamicState) -> StatusCode {
    dynamic
        .status
        .get(ix as usize)
        .copied()
        .unwrap_or(StatusCode::Ok)
}

/// Ранг статуса для текстовой агрегации и обратной совместимости вычислений.
pub fn status_rank(status: StatusCode) -> u8 {
    match status {
        StatusCode::Ok => 0,
        StatusCode::Surplus => 1,
        StatusCode::InProgress => 2,
        StatusCode::Expected => 3,
    }
}

/// Худший статус среди записей. Для оформления используйте [`StatusFlags`],
/// чтобы ожидание и избыток не скрывали друг друга.
pub fn worst_status(entries: &[EntryGeom], dynamic: &DynamicState) -> StatusCode {
    entries
        .iter()
        .map(|entry| status_at(entry.ix, dynamic))
        .max_by_key(|status| status_rank(*status))
        .unwrap_or(StatusCode::Ok)
}

/// Агрегированный худший статус отдела для существующих вычислительных сценариев.
pub fn department_status(
    objects: &[ObjectGeom],
    dynamic: &DynamicState,
    department: &ObjectGeom,
) -> StatusCode {
    let mut children: HashMap<&str, Vec<&ObjectGeom>> = HashMap::new();
    for object in objects {
        if let Some(parent) = &object.parent {
            children.entry(parent.as_str()).or_default().push(object);
        }
    }

    let mut worst = 0;
    let mut stack: Vec<&ObjectGeom> = children
        .get(department.id.as_str())
        .cloned()
        .unwrap_or_default();
    while let Some(current) = stack.pop() {
        match current.kind {
            NodeKind::Process => {
                for entry in current.requests.iter().chain(current.results.iter()) {
                    worst = worst.max(status_rank(status_at(entry.ix, dynamic)));
                }
            }
            NodeKind::Department => {
                stack.extend(
                    children
                        .get(current.id.as_str())
                        .cloned()
                        .unwrap_or_default(),
                );
            }
            _ => {}
        }
    }

    match worst {
        3 => StatusCode::Expected,
        2 => StatusCode::InProgress,
        1 => StatusCode::Surplus,
        _ => StatusCode::Ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_core::layout::Rect;
    use polygram_core::types::MetricValue;

    fn dept(id: &str, parent: Option<&str>) -> ObjectGeom {
        ObjectGeom {
            ix: 0,
            id: id.into(),
            name: "Отдел".into(),
            kind: NodeKind::Department,
            rect: Rect::new(0, 0, 10, 10),
            direction: None,
            requests: vec![],
            results: vec![],
            parent: parent.map(str::to_owned),
            icon: String::new(),
            description: String::new(),
        }
    }

    fn process(id: &str, parent: &str, entry_ixes: &[u32]) -> ObjectGeom {
        ObjectGeom {
            ix: 1,
            id: id.into(),
            name: "Процесс".into(),
            kind: NodeKind::Process,
            rect: Rect::new(0, 0, 5, 5),
            direction: None,
            requests: entry_ixes
                .iter()
                .map(|&ix| EntryGeom {
                    ix,
                    name: "r".into(),
                    title: "r".into(),
                    value: MetricValue::Number(0.0),
                    supplied: MetricValue::Number(0.0),
                    unit: String::new(),
                    description: String::new(),
                })
                .collect(),
            results: vec![],
            parent: Some(parent.into()),
            icon: String::new(),
            description: String::new(),
        }
    }

    fn dynamic(statuses: Vec<StatusCode>) -> DynamicState {
        DynamicState {
            status: statuses,
            ..Default::default()
        }
    }

    #[test]
    fn process_keeps_waiting_and_surplus_simultaneously() {
        let process = process("p", "d", &[0, 1]);
        let flags = StatusFlags::from_object(
            &process,
            &dynamic(vec![StatusCode::Expected, StatusCode::Surplus]),
        );
        assert_eq!(
            flags,
            StatusFlags {
                waiting: true,
                surplus: true
            }
        );
    }

    #[test]
    fn department_flags_include_nested_processes() {
        let objects = vec![
            dept("root", None),
            dept("child", Some("root")),
            process("p", "child", &[0, 1]),
        ];
        let flags = StatusFlags::from_department(
            &objects,
            &dynamic(vec![StatusCode::Surplus, StatusCode::InProgress]),
            &objects[0],
        );
        assert_eq!(
            flags,
            StatusFlags {
                waiting: true,
                surplus: true
            }
        );
    }

    #[test]
    fn empty_department_is_neutral() {
        let objects = vec![dept("d", None)];
        let flags = StatusFlags::from_department(&objects, &dynamic(vec![]), &objects[0]);
        assert_eq!(flags, StatusFlags::default());
        assert_eq!(
            department_status(&objects, &dynamic(vec![]), &objects[0]),
            StatusCode::Ok
        );
    }

    #[test]
    fn worst_status_priority_is_preserved() {
        let process = process("p", "d", &[0, 1]);
        assert_eq!(
            worst_status(
                &process.requests,
                &dynamic(vec![StatusCode::Surplus, StatusCode::Expected])
            ),
            StatusCode::Expected
        );
    }
}

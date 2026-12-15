//! Вычисление видимости объектов относительно текущего выделения.

use std::collections::HashSet;

use polygram_core::{NodeKind, ObjectGeom};

/// Раскрыт ли Отдел сам либо содержит выделенного потомка.
///
/// Раскрытие предков необходимо, чтобы выделенный Процесс, Контейнер или
/// Показатель не оставался скрытым под обложкой родительского Отдела.
pub fn department_is_revealed(
    objects: &[ObjectGeom],
    department_id: &str,
    selected_objects: &[String],
) -> bool {
    if selected_objects.iter().any(|id| id == department_id) {
        return true;
    }

    selected_objects.iter().any(|selected_id| {
        let mut current = objects
            .iter()
            .find(|object| &object.id == selected_id)
            .and_then(|object| object.parent.clone());
        let mut visited = HashSet::new();
        while let Some(parent_id) = current {
            if !visited.insert(parent_id.clone()) {
                return false;
            }
            if parent_id == department_id {
                return true;
            }
            current = objects
                .iter()
                .find(|object| object.id == parent_id && object.kind == NodeKind::Department)
                .and_then(|object| object.parent.clone());
        }
        false
    })
}

#[cfg(test)]
mod tests {
    use polygram_core::{layout::Rect, NodeKind, ObjectGeom};

    use super::department_is_revealed;

    fn object(id: &str, kind: NodeKind, parent: Option<&str>) -> ObjectGeom {
        ObjectGeom {
            ix: 0,
            id: id.to_owned(),
            name: id.to_owned(),
            kind,
            rect: Rect::new(0, 0, 16, 16),
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: parent.map(str::to_owned),
            icon: String::new(),
            description: String::new(),
        }
    }

    #[test]
    fn selected_descendant_reveals_whole_department_chain() {
        let objects = vec![
            object("root", NodeKind::Department, None),
            object("child", NodeKind::Department, Some("root")),
            object("process", NodeKind::Process, Some("child")),
        ];
        let selected = vec!["process".to_owned()];

        assert!(department_is_revealed(&objects, "root", &selected));
        assert!(department_is_revealed(&objects, "child", &selected));
        assert!(department_is_revealed(
            &objects,
            "child",
            &["child".to_owned()]
        ));
        assert!(!department_is_revealed(&objects, "root", &[]));
        assert!(!department_is_revealed(
            &objects,
            "child",
            &["root".to_owned()]
        ));
    }
}

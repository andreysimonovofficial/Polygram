//! Проекция реальной иерархии карты в древо Sidebar и его поиск.

use std::collections::{BTreeSet, HashSet};

use egui_lucide::Lucide;
use polygram_canvas::default_icon_for;
use polygram_core::{NodeKind, ObjectGeom};

pub const AGENT_ROOT_ID: &str = "agent-poly";
/// «Я» — пользователь Polygram, вершина иерархии над Поли.
pub const USER_ROOT_ID: &str = "user-me";
/// Экран «Сегодня»: он не узел и в иерархию не входит.
pub const TODAY_ID: &str = "today";
pub const NOTES_ID: &str = "notes";
pub const TASKS_ID: &str = "tasks";
const USER_DEFAULT_NAME: &str = "Я";

/// Экраны открываются вместо карты и в иерархию не входят.
pub fn is_screen_id(id: &str) -> bool {
    [TODAY_ID, NOTES_ID, TASKS_ID].contains(&id)
}

/// Вершина иерархии и Поли всегда есть в древе, хотя на карте их нет.
pub fn is_root_id(id: &str) -> bool {
    id == USER_ROOT_ID || id == AGENT_ROOT_ID
}

/// Введённое имя пользователя; пока его нет — «Я».
pub fn user_display_name(name: &str) -> &str {
    let name = name.trim();
    if name.is_empty() {
        USER_DEFAULT_NAME
    } else {
        name
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SidebarTargetKind {
    User,
    Poly,
    Department,
    Process,
}

/// Единая цель панели, чата, композера и настроек.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SidebarTarget {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: SidebarTargetKind,
    pub icon: Lucide,
    /// У Процесса указано, что должно получиться.
    pub has_result: bool,
}

impl SidebarTarget {
    pub fn poly() -> Self {
        Self {
            id: AGENT_ROOT_ID.to_owned(),
            name: "Поли".to_owned(),
            description: String::new(),
            kind: SidebarTargetKind::Poly,
            icon: Lucide::Bot,
            has_result: false,
        }
    }

    /// Имя хранит Sidebar: на карте пользователя нет.
    pub fn user(name: &str) -> Self {
        Self {
            id: USER_ROOT_ID.to_owned(),
            name: user_display_name(name).to_owned(),
            description: String::new(),
            kind: SidebarTargetKind::User,
            icon: Lucide::User,
            has_result: false,
        }
    }

    pub fn resolve(objects: &[ObjectGeom], selected_id: Option<&str>) -> Self {
        let Some(id) = selected_id else {
            return Self::poly();
        };
        let Some(object) = objects.iter().find(|object| object.id == id) else {
            return Self::poly();
        };
        Self::from_object(object).unwrap_or_else(Self::poly)
    }

    /// Отдел или Процесс карты; у остальных объектов чата нет.
    pub fn from_object(object: &ObjectGeom) -> Option<Self> {
        let kind = match object.kind {
            NodeKind::Process => SidebarTargetKind::Process,
            NodeKind::Department => SidebarTargetKind::Department,
            _ => return None,
        };
        Some(Self {
            id: object.id.clone(),
            name: object.name.clone(),
            description: object.description.clone(),
            kind,
            icon: default_icon_for(object.kind, &object.icon),
            has_result: !object.results.is_empty(),
        })
    }

    pub fn settings_title(&self) -> &'static str {
        match self.kind {
            SidebarTargetKind::User => "Настройки «Я»",
            SidebarTargetKind::Poly => "Настройки Поли",
            SidebarTargetKind::Department => "Настройки Отдела",
            SidebarTargetKind::Process => "Настройки Процесса",
        }
    }

    pub fn composer_hint(&self) -> String {
        match self.kind {
            SidebarTargetKind::User => String::new(),
            SidebarTargetKind::Poly => "Написать Поли...".to_owned(),
            SidebarTargetKind::Department => "Написать агенту отдела...".to_owned(),
            SidebarTargetKind::Process => "Написать агенту процесса...".to_owned(),
        }
    }

    pub fn code(&self) -> Option<String> {
        (!is_root_id(&self.id)).then(|| format!("#{}", self.id))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SidebarNodeKind {
    User,
    Agent,
    Enterprise,
    Department,
    Process,
    Meeting,
    /// «Сегодня», «Заметки» или «Задачи».
    Screen,
}

#[derive(Clone, Debug)]
pub struct SidebarNode {
    pub id: String,
    pub name: String,
    pub code: String,
    pub kind: SidebarNodeKind,
    /// Та же иконка, что на карте.
    pub icon: Lucide,
    pub children: Vec<SidebarNode>,
}

#[derive(Clone, Copy, Debug)]
pub struct FlatSidebarNode<'a> {
    pub node: &'a SidebarNode,
    pub depth: usize,
    pub has_children: bool,
    pub expanded: bool,
}

/// Построить древо «Я» → Поли → объекты карты без отдельной демонстрационной модели.
pub fn build_tree(objects: &[ObjectGeom], user_name: &str) -> Vec<SidebarNode> {
    let ids: HashSet<&str> = objects
        .iter()
        .filter(|object| matches!(object.kind, NodeKind::Department | NodeKind::Process))
        .map(|object| object.id.as_str())
        .collect();
    let mut visited = HashSet::new();
    let mut children = Vec::new();
    for object in objects
        .iter()
        .filter(|object| matches!(object.kind, NodeKind::Department | NodeKind::Process))
    {
        let is_root = object
            .parent
            .as_deref()
            .is_none_or(|parent| !ids.contains(parent));
        if is_root {
            children.push(build_node(object, objects, true, &mut visited));
        }
    }
    let poly = SidebarNode {
        id: AGENT_ROOT_ID.to_owned(),
        name: "Поли".to_owned(),
        code: String::new(),
        kind: SidebarNodeKind::Agent,
        icon: Lucide::Bot,
        children,
    };
    vec![SidebarNode {
        id: USER_ROOT_ID.to_owned(),
        name: user_display_name(user_name).to_owned(),
        code: String::new(),
        kind: SidebarNodeKind::User,
        icon: Lucide::User,
        children: vec![poly],
    }]
}

fn build_node(
    object: &ObjectGeom,
    objects: &[ObjectGeom],
    root: bool,
    visited: &mut HashSet<String>,
) -> SidebarNode {
    visited.insert(object.id.clone());
    let kind = match object.kind {
        NodeKind::Process => SidebarNodeKind::Process,
        NodeKind::Department if root => SidebarNodeKind::Enterprise,
        _ => SidebarNodeKind::Department,
    };
    let code = format!("#{}", object.id);
    let mut children = Vec::new();
    for child in objects
        .iter()
        .filter(|child| matches!(child.kind, NodeKind::Department | NodeKind::Process))
        .filter(|child| child.parent.as_deref() == Some(object.id.as_str()))
    {
        if !visited.contains(&child.id) {
            children.push(build_node(child, objects, false, visited));
        }
    }
    SidebarNode {
        id: object.id.clone(),
        name: object.name.clone(),
        code,
        kind,
        icon: default_icon_for(object.kind, &object.icon),
        children,
    }
}

/// Развернуть только видимые строки; поиск временно раскрывает всех предков совпадений.
pub fn flatten_visible<'a>(
    nodes: &'a [SidebarNode],
    query: &str,
    expanded: &BTreeSet<String>,
) -> Vec<FlatSidebarNode<'a>> {
    let query = query.trim().to_lowercase();
    let mut rows = Vec::new();
    for node in nodes {
        flatten_node(node, 0, &query, expanded, &mut rows);
    }
    rows
}

fn flatten_node<'a>(
    node: &'a SidebarNode,
    depth: usize,
    query: &str,
    expanded: &BTreeSet<String>,
    rows: &mut Vec<FlatSidebarNode<'a>>,
) {
    if !matches_tree(node, query) {
        return;
    }
    let has_children = !node.children.is_empty();
    let is_expanded = if query.is_empty() {
        expanded.contains(&node.id)
    } else {
        has_children
    };
    rows.push(FlatSidebarNode {
        node,
        depth,
        has_children,
        expanded: is_expanded,
    });
    if has_children && is_expanded {
        for child in &node.children {
            flatten_node(child, depth + 1, query, expanded, rows);
        }
    }
}

fn matches_tree(node: &SidebarNode, query: &str) -> bool {
    if query.is_empty()
        || node.name.to_lowercase().contains(query)
        || node.code.to_lowercase().contains(query)
        || node.id.to_lowercase().contains(query)
    {
        return true;
    }
    node.children.iter().any(|child| matches_tree(child, query))
}

/// Собрать идентификаторы предков Процесса для его раскрытия в древе.
pub fn ancestor_ids(objects: &[ObjectGeom], object_id: &str) -> BTreeSet<String> {
    let mut ancestors = BTreeSet::new();
    ancestors.insert(USER_ROOT_ID.to_owned());
    ancestors.insert(AGENT_ROOT_ID.to_owned());
    let mut current = objects
        .iter()
        .find(|object| object.id == object_id)
        .and_then(|object| object.parent.clone());
    let mut visited = HashSet::new();
    while let Some(id) = current {
        if !visited.insert(id.clone()) {
            break;
        }
        ancestors.insert(id.clone());
        current = objects
            .iter()
            .find(|object| object.id == id)
            .and_then(|object| object.parent.clone());
    }
    ancestors
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_core::layout::Rect;

    fn object(id: &str, name: &str, kind: NodeKind, parent: Option<&str>) -> ObjectGeom {
        ObjectGeom {
            ix: 0,
            id: id.to_owned(),
            name: name.to_owned(),
            kind,
            parent: parent.map(str::to_owned),
            rect: Rect::new(0, 0, 10, 10),
            direction: None,
            icon: String::new(),
            description: String::new(),
            requests: Vec::new(),
            results: Vec::new(),
        }
    }

    fn tree() -> Vec<SidebarNode> {
        build_tree(&[
            object("1", "Альфа", NodeKind::Department, None),
            object("2", "Операции", NodeKind::Department, Some("1")),
            object("205", "Рубка леса", NodeKind::Process, Some("2")),
        ], "")
    }

    #[test]
    fn user_stands_above_poly_and_shows_the_entered_name() {
        let top = &tree()[0];
        assert_eq!((top.id.as_str(), top.name.as_str()), (USER_ROOT_ID, "Я"));
        assert_eq!(top.kind, SidebarNodeKind::User);
        assert_eq!(top.children.len(), 1);
        assert_eq!(top.children[0].id, AGENT_ROOT_ID);
        assert_eq!(build_tree(&[], "  Андрей ")[0].name, "Андрей");
        assert_eq!(SidebarTarget::user("  ").name, "Я");
        assert_eq!(SidebarTarget::user("Андрей").code(), None);
    }

    #[test]
    fn tree_uses_real_hierarchy_and_enterprise_codes() {
        let tree = tree();
        let enterprise = &tree[0].children[0].children[0];
        assert_eq!(enterprise.kind, SidebarNodeKind::Enterprise);
        assert_eq!(enterprise.code, "#1");
        assert_eq!(enterprise.children[0].kind, SidebarNodeKind::Department);
        assert_eq!(enterprise.children[0].children[0].id, "205");
    }

    #[test]
    fn search_keeps_matching_descendants_and_expands_ancestors() {
        let tree = tree();
        let rows = flatten_visible(&tree, "рубка", &BTreeSet::new());
        let ids: Vec<&str> = rows.iter().map(|row| row.node.id.as_str()).collect();
        assert_eq!(ids, [USER_ROOT_ID, AGENT_ROOT_ID, "1", "2", "205"]);
        assert!(rows.iter().all(|row| row.expanded || !row.has_children));
        assert!(flatten_visible(&tree, "отсутствует", &BTreeSet::new()).is_empty());
    }

    #[test]
    fn ancestors_include_agent_and_stop_at_root() {
        let objects = [
            object("1", "Альфа", NodeKind::Department, None),
            object("2", "Операции", NodeKind::Department, Some("1")),
            object("205", "Рубка леса", NodeKind::Process, Some("2")),
        ];
        let ancestors = ancestor_ids(&objects, "205");
        assert!(ancestors.contains(USER_ROOT_ID));
        assert!(ancestors.contains(AGENT_ROOT_ID));
        assert!(ancestors.contains("1"));
        assert!(ancestors.contains("2"));
        assert!(!ancestors.contains("205"));
    }
}

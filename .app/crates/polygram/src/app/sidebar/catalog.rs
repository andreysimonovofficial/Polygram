//! Что можно отметить в заметке знаком «@»: отделы, процессы, показатели, Поли и сам человек.

use std::collections::{BTreeMap, HashMap, HashSet};

use egui_lucide::Lucide;
use polygram_core::{runtime::Published, Direction, EntryIx, Hierarchy, NodeKind};

use super::model::SidebarTarget;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetKind {
    Department,
    Person,
    Process,
    Metric,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    /// Номер, который видит человек; у Поли и «Я» внутренний.
    pub id: String,
    pub name: String,
    pub kind: TargetKind,
    pub icon: Lucide,
    /// Где стоит показатель: Процессы, у которых он в Результате, затем в Запросе.
    pub makers: Vec<String>,
    pub users: Vec<String>,
}

impl Target {
    /// Номер для человека.
    pub fn code(&self) -> &str {
        if self.kind == TargetKind::Person {
            ""
        } else {
            &self.id
        }
    }

    pub fn label(&self) -> String {
        match self.kind {
            TargetKind::Process | TargetKind::Metric => format!("{} {}", self.id, self.name),
            _ => self.name.clone(),
        }
    }
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct Catalog {
    revision: Option<(u64, String)>,
    targets: Vec<Target>,
    index: HashMap<String, usize>,
}

/// Имя внутри `[@Имя](polygram:номер)`: скобки в нём закрыли бы ссылку раньше.
pub fn plain_name(name: &str) -> String {
    name.replace('[', "(")
        .replace(']', ")")
        .replace(['\n', '\r', '`', '\\'], " ")
        .trim()
        .to_owned()
}

impl Catalog {
    pub fn is_fresh(&self, revision: u64, user: &str) -> bool {
        self.revision
            .as_ref()
            .is_some_and(|(known, name)| *known == revision && name == user)
    }

    pub fn new(
        published: &Published,
        hierarchy: &Hierarchy,
        metric_ids: &BTreeMap<String, String>,
        user: &str,
    ) -> Self {
        let mut targets: Vec<Target> = Vec::new();
        for person in [SidebarTarget::poly(), SidebarTarget::user(user)] {
            targets.push(Target {
                id: person.id,
                name: person.name,
                kind: TargetKind::Person,
                icon: person.icon,
                makers: Vec::new(),
                users: Vec::new(),
            });
        }
        let mut metrics: BTreeMap<&str, Target> = BTreeMap::new();
        for object in &published.geometry.objects {
            let kind = match object.kind {
                NodeKind::Department => TargetKind::Department,
                NodeKind::Process => TargetKind::Process,
                _ => continue,
            };
            let Some(target) = SidebarTarget::from_object(object) else {
                continue;
            };
            targets.push(Target {
                id: target.id,
                name: target.name,
                kind,
                icon: target.icon,
                makers: Vec::new(),
                users: Vec::new(),
            });
            for (entries, direction) in [
                (&object.results, Direction::Result),
                (&object.requests, Direction::Request),
            ] {
                for entry in entries {
                    let definition =
                        hierarchy.metric_def(hierarchy.object_metric(EntryIx(entry.ix)).metric_def);
                    let Some(code) = metric_ids.get(&definition.ext_id) else {
                        continue;
                    };
                    let metric = metrics.entry(code).or_insert_with(|| Target {
                        id: code.clone(),
                        name: definition.name.clone(),
                        kind: TargetKind::Metric,
                        icon: Lucide::Gauge,
                        makers: Vec::new(),
                        users: Vec::new(),
                    });
                    let places = if direction == Direction::Result {
                        &mut metric.makers
                    } else {
                        &mut metric.users
                    };
                    if !places.contains(&object.id) {
                        places.push(object.id.clone());
                    }
                    // Название меняют у показателя внутри Процесса: главное то, что в Результате.
                    let title = if entry.title.is_empty() {
                        &entry.name
                    } else {
                        &entry.title
                    };
                    if direction == Direction::Result && metric.makers.len() == 1
                        || metric.makers.is_empty() && metric.users.len() == 1
                    {
                        metric.name.clone_from(title);
                    }
                }
            }
        }
        targets.extend(metrics.into_values());
        targets.sort_by_cached_key(|target| {
            (
                target.kind != TargetKind::Person,
                target.name.to_lowercase(),
                target.id.clone(),
            )
        });
        let index = targets
            .iter()
            .enumerate()
            .map(|(index, target)| (target.id.clone(), index))
            .collect();
        Self {
            revision: Some((published.rev, user.to_owned())),
            targets,
            index,
        }
    }

    #[cfg(test)]
    pub fn of(targets: Vec<Target>) -> Self {
        let index = targets
            .iter()
            .enumerate()
            .map(|(index, target)| (target.id.clone(), index))
            .collect();
        Self {
            revision: None,
            targets,
            index,
        }
    }

    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    /// `mark` — номер из отметки: `370` или `370/todo_1` в прежних заметках.
    pub fn get(&self, mark: &str) -> Option<&Target> {
        self.index
            .get(mark.split('/').next().unwrap_or_default())
            .map(|index| &self.targets[*index])
    }

    /// Кто исполняет: сам узел, а у показателя Процесс, который его создаёт.
    pub fn owner(&self, mark: &str) -> Option<&Target> {
        let target = self.get(mark)?;
        match target.kind {
            TargetKind::Metric => self.get(target.makers.first().or(target.users.first())?),
            _ => Some(target),
        }
    }

    /// Номера показателей этого Процесса.
    pub fn metrics_of(&self, node: &str) -> Vec<String> {
        let of = |target: &&Target| {
            target
                .makers
                .iter()
                .chain(&target.users)
                .any(|id| id == node)
        };
        self.targets
            .iter()
            .filter(of)
            .map(|target| target.id.clone())
            .collect()
    }

    /// Где стоит показатель, словами.
    pub fn place(&self, target: &Target) -> String {
        let names = |ids: &[String]| {
            ids.iter()
                .filter_map(|id| self.get(id))
                .map(Target::label)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let sides = [
            ("Результат", names(&target.makers)),
            ("Запрос", names(&target.users)),
        ];
        sides
            .into_iter()
            .filter(|(_, names)| !names.is_empty())
            .map(|(side, names)| format!("{side}: {names}"))
            .collect::<Vec<_>>()
            .join(". ")
    }

    /// Подходящее под набранное: по части названия или началу номера. Точные совпадения выше.
    pub fn find(&self, query: &str, kind: TargetKind) -> Vec<&Target> {
        let query = query.trim().trim_start_matches('#').to_lowercase();
        let mut found: Vec<(u8, &Target)> = self
            .targets
            .iter()
            .filter(|target| target.kind == kind)
            .filter_map(|target| {
                let name = target.name.to_lowercase();
                let rank = match () {
                    () if query.is_empty() => 0,
                    () if target.code().starts_with(&query) => 0,
                    () if name.starts_with(&query) => 1,
                    () if name.contains(&query) => 2,
                    () => return None,
                };
                Some((rank, target))
            })
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, target)| target).collect()
    }

    /// Отметки, чьи названия на карте изменились.
    pub fn renamed(&self, before: &Self) -> Vec<(String, String)> {
        let changed = self.targets.iter().filter(|target| {
            before
                .get(&target.id)
                .is_some_and(|old| old.name != target.name)
        });
        changed
            .map(|target| (target.id.clone(), target.name.clone()))
            .collect()
    }
}

/// Раздаёт номера новым показателям. Один и тот же показатель на двух компьютерах обычно получает один номер.
/// Возвращает `true`, если номера изменились.
pub fn number_metrics(published: &Published, ids: &mut BTreeMap<String, String>) -> bool {
    let objects: HashSet<&str> = published
        .geometry
        .objects
        .iter()
        .map(|object| object.id.as_str())
        .collect();
    let mut taken = HashSet::new();
    let known = ids.len();
    // Номер мог совпасть с номером узла, созданного на другом компьютере.
    ids.retain(|_, code| !objects.contains(code.as_str()) && taken.insert(code.clone()));
    let mut changed = known != ids.len();
    for definition in &published.metric_defs {
        if ids.contains_key(&definition.id) {
            continue;
        }
        let hash = definition
            .id
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
            });
        let mut width = 3;
        let code = loop {
            let count = 10_u64.pow(width);
            let start = (hash >> 7) % count;
            let free = (0..count)
                .map(|step| format!("{:0width$}", (start + step) % count, width = width as usize))
                .find(|code| {
                    (width == 3 || !code.starts_with('0'))
                        && !objects.contains(code.as_str())
                        && !taken.contains(code)
                });
            // Когда занято больше половины трёхзначных, номера становятся длиннее.
            match free {
                Some(code) if width > 3 || objects.len() + taken.len() < 900 => break code,
                _ => width += 1,
            }
        };
        taken.insert(code.clone());
        ids.insert(definition.id.clone(), code);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use polygram_core::Command;

    use super::*;
    use crate::app::test_support::test_app;

    #[test]
    fn metric_shared_by_two_processes_has_one_visible_number() {
        let (mut app, directory) = test_app("catalog");
        for (id, name) in [("504", "YouTube"), ("105", "Эфиры")] {
            app.apply_cmd(Command::AddObject {
                id: Some(id.to_owned()),
                name: name.to_owned(),
                kind: NodeKind::Process,
                author: None,
                at: Some([id.len() as i32 * 7, id.parse::<i32>().unwrap() / 4]),
                parent: None,
                direction: None,
                icon: None,
                description: None,
            });
        }
        app.apply_cmd(Command::AddMetricDef {
            id: Some("m".to_owned()),
            name: "Подписчики".to_owned(),
            kind: Default::default(),
            unit: String::new(),
            api: None,
        });
        for (object, dir) in [("504", Direction::Result), ("105", Direction::Request)] {
            app.apply_cmd(Command::AddMetricEntry {
                object: object.to_owned(),
                dir,
                id: Some("Подписчики".to_owned()),
                metric_def: "m".to_owned(),
                name: "Подписчики".to_owned(),
                value: Default::default(),
                required: Default::default(),
                max: None,
                fact: Default::default(),
            });
        }
        let mut ids = BTreeMap::new();
        assert!(number_metrics(&app.published(), &mut ids));
        assert!(!number_metrics(&app.published(), &mut ids));
        let code = ids["m"].clone();
        assert!(code.len() == 3 && code != "504" && code != "105");

        let catalog = Catalog::new(&app.published(), app.engine.hierarchy(), &ids, "Андрей");
        let found = catalog.find(&code[..2], TargetKind::Metric);
        assert_eq!(found.len(), 1);
        assert_eq!(
            catalog.place(found[0]),
            "Результат: 504 YouTube. Запрос: 105 Эфиры"
        );
        assert_eq!(catalog.owner(&format!("{code}/todo_1")).unwrap().id, "504");
        assert_eq!(catalog.metrics_of("105"), [code.clone()]);
        assert_eq!(catalog.find("эфи", TargetKind::Process)[0].id, "105");
        assert_eq!(catalog.find("", TargetKind::Person).len(), 2);

        // Номер занял узел с другого компьютера: показатель получает новый.
        ids.insert("m".to_owned(), "504".to_owned());
        assert!(number_metrics(&app.published(), &mut ids));
        assert_ne!(ids["m"], "504");
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

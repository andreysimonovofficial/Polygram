//! Данные объекта в иерархии.

use crate::types::*;

#[derive(Clone, Debug)]
pub struct ObjectData {
    pub ix: ObjectIx,
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub parent: Option<ObjectIx>,
    pub children: Vec<ObjectIx>,
    pub direction: Option<ContainerDirection>,
    /// Порядок отрисовки (z-индекс): объекты с большим `z_order` рисуются поверх
    /// объектов с меньшим. Присваивается при создании (новейший поверх всех) и
    /// при каждом перемещении (`Command::MoveObject`), чтобы последний
    /// перетащенный объект оставался на верхнем слое.
    pub z_order: u32,
    /// Для узла tipo Metric — индекс в `object_metrics` (EntryIx).
    pub entry_ix: Option<EntryIx>,
    pub requests: Vec<EntryIx>,
    pub results: Vec<EntryIx>,
    pub alive: bool,
    /// Имя иконки Lucide для обложки объекта (пусто = иконка по умолчанию для типа).
    pub icon: String,
    /// Краткое описание Отдела или Процесса, общее для UI и MCP.
    pub description: String,
}

/// Команды объектов: AddObject, RemoveObject, RenameObject, SetObjectParent.
use crate::{
    command::Applied,
    error::Result,
    layout::{footprint_for, Rect},
    Engine,
};

pub fn handle_add_object(
    engine: &mut Engine,
    id: Option<String>,
    name: String,
    kind: NodeKind,
    at: Option<[i32; 2]>,
    parent: Option<String>,
    icon: Option<String>,
    description: Option<String>,
    direction: Option<ContainerDirection>,
) -> Result<Applied> {
    // Контейнер должен иметь направление.
    if kind == NodeKind::Container && direction.is_none() {
        return Err(crate::error::EngineError::InvalidConnection(
            "контейнер должен иметь направление (Запрос или Результат)".to_owned(),
        ));
    }
    // Показатель — лист, не может иметь направления.
    if kind == NodeKind::Metric && direction.is_some() {
        return Err(crate::error::EngineError::InvalidConnection(
            "показатель не может иметь направления".to_owned(),
        ));
    }
    // Родитель должен иметь возможность иметь детей.
    if let Some(p) = &parent {
        let p_ix = engine
            .hier
            .find_object(p)
            .ok_or_else(|| crate::error::EngineError::ObjectNotFound(p.clone()))?;
        if !engine.hier.object(p_ix).kind.can_have_children() {
            return Err(crate::error::EngineError::ObjectNotFound(format!(
                "объект «{}» не может иметь дочерние объекты",
                engine.hier.object(p_ix).name
            )));
        }
    }

    let (w, h) = match kind {
        NodeKind::Department => (34, 34),
        NodeKind::Process => {
            let (w, h) = footprint_for(kind, 0, 0);
            (w as i32, h as i32)
        }
        NodeKind::Container => {
            let (w, h) = footprint_for(kind, 0, 0);
            (w as i32, h as i32)
        }
        NodeKind::Metric => {
            let (w, h) = footprint_for(kind, 0, 0);
            (w as i32, h as i32)
        }
    };
    let parent_ix = match &parent {
        Some(p) => Some(
            engine
                .hier
                .find_object(p)
                .ok_or_else(|| crate::error::EngineError::ObjectNotFound(p.clone()))?,
        ),
        None => None,
    };
    let (ix, gx, gy) = match at {
        Some([x, y]) => {
            // Наложение разрешено по умолчанию: объект размещается в указанных
            // координатах независимо от наличия других объектов nearby.
            let ix = engine.hier.add_object(
                id,
                name,
                kind,
                parent_ix,
                direction,
                icon.clone(),
                description.clone(),
            )?;
            engine.sync_sizes();
            (ix, x, y)
        }
        None => {
            let ix = engine.hier.add_object(
                id,
                name,
                kind,
                parent_ix,
                direction,
                icon.clone(),
                description.clone(),
            )?;
            engine.sync_sizes();
            let (x, y) = if let Some(p) = parent_ix {
                engine
                    .layout
                    .find_free_in_parent(p, w, h)
                    .unwrap_or_else(|| engine.layout.next_auto_slot(w, h))
            } else {
                engine.layout.next_auto_slot(w, h)
            };
            (ix, x, y)
        }
    };
    engine.layout.place(ix, Rect::new(gx, gy, w, h));
    // Если добавляется отдел под родительским отделом — растягиваем родителя под нового ребёнка.
    if kind == NodeKind::Department {
        if let Some(p) = parent_ix {
            engine.expand_department_to_fit(p);
        }
    }
    engine
        .pending
        .push(crate::event::EventKind::ObjectAdded { object: ix.0 });
    engine.pending.push(crate::event::EventKind::ObjectMoved {
        object: ix.0,
        gx,
        gy,
    });
    Ok(Applied {
        created: Some(engine.hier.object(ix).id.clone()),
        at: Some([gx, gy]),
        ..Applied::default()
    })
}

/// Удалить объект и всё его поддерево, включая вложенные Отделы, записи и связи.
pub fn handle_remove_object(engine: &mut Engine, object: &str) -> Result<Applied> {
    let root = engine.find_object(object)?;
    let parent_ix = engine.hier.object(root).parent;
    let mut objects = Vec::new();
    let mut entries = Vec::new();
    collect_subtree(engine, root, &mut objects, &mut entries);
    entries.sort_unstable_by_key(|entry| entry.0);
    entries.dedup();

    for entry in entries {
        remove_entry_completely(engine, entry);
    }
    for object_ix in objects.into_iter().rev() {
        if engine.hier.object(object_ix).kind == NodeKind::Metric {
            continue;
        }
        engine.layout.unplace(object_ix);
        engine.hier.remove_object_slot(object_ix);
        engine.pending.push(crate::event::EventKind::ObjectRemoved {
            object: object_ix.0,
        });
    }
    if let Some(parent) = parent_ix {
        engine.shrink_department_to_fit(parent);
    }
    Ok(Applied::default())
}

/// Собрать объекты поддерева и все записи, включая записи обратной совместимости.
fn collect_subtree(
    engine: &Engine,
    object_ix: ObjectIx,
    objects: &mut Vec<ObjectIx>,
    entries: &mut Vec<EntryIx>,
) {
    let object = engine.hier.object(object_ix);
    objects.push(object_ix);
    entries.extend(object.requests.iter().chain(object.results.iter()).copied());
    if let Some(entry) = object.entry_ix {
        entries.push(entry);
    }
    for child in &object.children {
        collect_subtree(engine, *child, objects, entries);
    }
}

/// Удалить запись, все входящие или исходящие связи и её объект на иерархии.
pub(crate) fn remove_entry_completely(engine: &mut Engine, entry: EntryIx) {
    if !engine.hier.object_metric(entry).alive {
        return;
    }
    let edges: Vec<crate::types::EdgeIx> = match engine.hier.object_metric(entry).direction {
        Direction::Result => engine.hier.out_entries(entry).collect(),
        Direction::Request => engine.hier.in_entries(entry).collect(),
    };
    for edge in edges {
        let data = engine.hier.edge(edge);
        let (source, target) = (data.from, data.to);
        engine.hier.remove_edge_internal(edge);
        match engine.hier.object_metric(entry).direction {
            Direction::Result => engine.vals.mark_in(target),
            Direction::Request => engine.vals.mark_out(source),
        }
    }
    engine.vals.reset_metric(entry);
    engine.hier.remove_object_metric(entry);
    engine
        .pending
        .push(crate::event::EventKind::MetricRemoved { metric: entry.0 });
}

pub fn handle_rename_object(engine: &mut Engine, object: &str, name: String) -> Result<Applied> {
    let ix = engine.find_object(object)?;
    engine.hier.rename_object(ix, name);
    engine
        .pending
        .push(crate::event::EventKind::ObjectRenamed { object: ix.0 });
    Ok(Applied::default())
}

pub fn handle_set_object_parent(
    engine: &mut Engine,
    object: &str,
    parent: Option<String>,
) -> Result<Applied> {
    let object_ix = engine.find_object(object)?;
    let parent_ix = match &parent {
        Some(p) => Some(
            engine
                .hier
                .find_object(p)
                .ok_or_else(|| crate::error::EngineError::ObjectNotFound(p.clone()))?,
        ),
        None => None,
    };

    if let Some(p) = parent_ix {
        if p == object_ix {
            return Err(crate::error::EngineError::ObjectNotFound(
                "нельзя назначить родителем самого себя".to_owned(),
            ));
        }
        if engine.hier.is_descendant_of(p, object_ix) {
            return Err(crate::error::EngineError::ObjectNotFound(
                "нельзя назначить родителем своего потомка (цикл)".to_owned(),
            ));
        }
    }

    let old_parent = engine.hier.object(object_ix).parent;
    if old_parent == parent_ix {
        return Ok(Applied::default());
    }

    // Обновляем поле parent в ObjectData.
    engine.hier.objects[object_ix.idx()].parent = parent_ix;
    // Переносим объект между списками детей родителей (в ObjectData.children).
    if let Some(old_p) = old_parent {
        engine.hier.objects[old_p.idx()]
            .children
            .retain(|&c| c != object_ix);
    }
    if let Some(p) = parent_ix {
        engine.hier.objects[p.idx()].children.push(object_ix);
    }

    // Если объект перемещён в отдел — растягиваем отдел под него.
    if let Some(p) = parent_ix {
        engine.expand_department_to_fit(p);
    } else if let Some(old_p) = old_parent {
        // Ушли из отдела — попробуем сжать старый отдел.
        engine.shrink_department_to_fit(old_p);
    }

    engine.pending.push(crate::event::EventKind::ObjectMoved {
        object: object_ix.0,
        gx: engine.layout.rect_of(object_ix).x,
        gy: engine.layout.rect_of(object_ix).y,
    });
    Ok(Applied::default())
}

/// Установить иконку обложки для объекта (Процесс или Отдел).
pub fn handle_set_object_icon(engine: &mut Engine, object: &str, icon: String) -> Result<Applied> {
    let object_ix = engine.find_object(object)?;
    let o = engine.hier.object(object_ix);
    if !matches!(o.kind, NodeKind::Process | NodeKind::Department) {
        return Err(crate::error::EngineError::ObjectNotFound(
            "иконку обложки можно назначить только Процессу или Отделу".to_owned(),
        ));
    }
    engine.hier.objects[object_ix.idx()].icon = icon;
    engine.pending.push(crate::event::EventKind::ObjectMoved {
        object: object_ix.0,
        gx: engine.layout.rect_of(object_ix).x,
        gy: engine.layout.rect_of(object_ix).y,
    });
    Ok(Applied::default())
}

/// Установить каноническое описание Отдела или Процесса.
pub fn handle_set_object_description(
    engine: &mut Engine,
    object: &str,
    description: String,
) -> Result<Applied> {
    let object_ix = engine.find_object(object)?;
    let kind = engine.hier.object(object_ix).kind;
    if !matches!(kind, NodeKind::Process | NodeKind::Department) {
        return Err(crate::error::EngineError::ObjectNotFound(
            "описание можно назначить только Процессу или Отделу".to_owned(),
        ));
    }
    engine.hier.objects[object_ix.idx()].description = description.trim().to_owned();
    engine.pending.push(crate::event::EventKind::ObjectMoved {
        object: object_ix.0,
        gx: engine.layout.rect_of(object_ix).x,
        gy: engine.layout.rect_of(object_ix).y,
    });
    Ok(Applied::default())
}

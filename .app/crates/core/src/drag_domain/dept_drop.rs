//! Расчёт команд при дропе отдела.

use crate::command::Command;
use crate::drag_domain::free_cell::find_free_cell_in_dept_domain;
use crate::geometry::{Geometry, ObjectGeom};
use crate::types::NodeKind;

/// Результат расчёта команд при дропе отдела.
pub struct DepartmentDropResult {
    pub commands: Vec<Command>,
    pub final_cell: (i32, i32),
    pub reparent_dept: Option<String>,
}

/// Является ли `dept_id` предком `dragged` по цепочке `parent` (включая прямую).
fn is_ancestor_of(geometry: &Geometry, dept_id: &str, dragged: &ObjectGeom) -> bool {
    let mut parent = dragged.parent.as_deref();
    while let Some(pid) = parent {
        if pid == dept_id {
            return true;
        }
        parent = geometry
            .objects
            .iter()
            .find(|o| o.id == pid)
            .and_then(|o| o.parent.as_deref());
    }
    false
}

/// Рассчитать команды при дропе отдела.
pub fn compute_department_drop(
    geometry: &Geometry,
    dragged_id: &str,
    start_cell: (i32, i32),
    drop_cell: (i32, i32),
    over_dept: Option<&str>,
    dragged_size: (i32, i32),
    target: Option<&ObjectGeom>,
) -> DepartmentDropResult {
    // Над отделом — репарентинг (модал обрабатывается на UI-слое).
    if let Some(dept_id) = over_dept {
        if geometry
            .objects
            .iter()
            .any(|o| o.id == dept_id && o.kind == NodeKind::Department)
        {
            let dragged = geometry.objects.iter().find(|o| o.id == dragged_id);

            // Если dragged уже находится внутри целевого отдела (на любом уровне
            // вложенности), не открываем диалог репарентинга: просто перемещаем
            // на фактическую позицию.
            if let Some(d) = dragged {
                if is_ancestor_of(geometry, dept_id, d) {
                    if drop_cell != start_cell {
                        return DepartmentDropResult {
                            commands: vec![Command::MoveObject {
                                object: dragged_id.to_owned(),
                                at: [drop_cell.0, drop_cell.1],
                            }],
                            final_cell: drop_cell,
                            reparent_dept: None,
                        };
                    }
                    return DepartmentDropResult {
                        commands: Vec::new(),
                        final_cell: start_cell,
                        reparent_dept: None,
                    };
                }
            }

            let final_cell = if target.map_or(false, |t| t.kind == NodeKind::Department) {
                find_free_cell_in_dept_domain(
                    geometry,
                    dept_id,
                    dragged_size.0,
                    dragged_size.1,
                    dragged_id,
                )
                .unwrap_or(drop_cell)
            } else {
                drop_cell
            };

            let mut commands: Vec<Command> = vec![
                Command::SetObjectParent {
                    object: dragged_id.to_owned(),
                    parent: Some(dept_id.to_owned()),
                },
                Command::MoveObject {
                    object: dragged_id.to_owned(),
                    at: [final_cell.0, final_cell.1],
                },
            ];

            // Отдел перевозит всех своих прямых детей с собой.
            if let Some(d) = dragged {
                if d.kind == NodeKind::Department {
                    let dx = final_cell.0 - start_cell.0;
                    let dy = final_cell.1 - start_cell.1;
                    for child in geometry
                        .objects
                        .iter()
                        .filter(|o| o.parent.as_deref() == Some(dragged_id))
                    {
                        commands.push(Command::MoveObject {
                            object: child.id.clone(),
                            at: [child.rect.x + dx, child.rect.y + dy],
                        });
                    }
                }
            }

            return DepartmentDropResult {
                commands,
                final_cell,
                reparent_dept: Some(dept_id.to_owned()),
            };
        }
    }
    // Свободная клетка — просто перемещение.
    if drop_cell != start_cell {
        return DepartmentDropResult {
            commands: vec![Command::MoveObject {
                object: dragged_id.to_owned(),
                at: [drop_cell.0, drop_cell.1],
            }],
            final_cell: drop_cell,
            reparent_dept: None,
        };
    }
    DepartmentDropResult {
        commands: Vec::new(),
        final_cell: start_cell,
        reparent_dept: None,
    }
}

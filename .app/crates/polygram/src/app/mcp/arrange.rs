//! Расстановка содержимого Отдела одним действием.

use polygram_core::{layout::Rect, Command, NodeKind, ObjectGeom, Scope};
use serde_json::{json, Value as JsonValue};

use super::commands::optional_str;
use super::objects::descendants;
use crate::app::departments::geometry_with_predictions;
use crate::app::{persistence, PolygramApp};

/// Просвет между узлами, в клетках.
pub(super) const GAP: i32 = 2;
/// Шапка Отдела над его содержимым.
pub(super) const HEADER: i32 = 5;

/// Узлы одного уровня с настоящими размерами: рамка Отдела считается по содержимому.
fn level(app: &PolygramApp, parent: Option<&str>) -> Vec<ObjectGeom> {
    let mut nodes = geometry_with_predictions(&app.canvas.objects, None, None).objects;
    nodes.retain(|object| {
        object.parent.as_deref() == parent
            && matches!(object.kind, NodeKind::Department | NodeKind::Process)
    });
    nodes
}

pub(super) fn arrange(app: &mut PolygramApp, params: &JsonValue) -> Result<JsonValue, String> {
    let parent = optional_str(params, "parent_id")?.filter(|id| !id.is_empty());
    if let Some(id) = &parent {
        let object = app
            .engine
            .find_object(id)
            .map_err(|error| error.to_string())?;
        if app.engine.hierarchy().object(object).kind != NodeKind::Department {
            return Err("Расставить можно содержимое Отдела.".to_owned());
        }
    }
    let order: Vec<String> = match params.get("order") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(list) => serde_json::from_value(list.clone())
            .map_err(|_| "order — это список ID узлов.".to_owned())?,
    };
    let layout = optional_str(params, "layout")?;
    let count = level(app, parent.as_deref()).len();
    let columns = match layout.as_deref() {
        None | Some("grid") => (count as f32).sqrt().ceil() as usize,
        Some("row") => count,
        Some("column") => 1,
        Some(other) => {
            return Err(format!(
                "Неизвестная расстановка: {other}. Есть row, column и grid."
            ))
        }
    };
    if count == 0 {
        return Err("Внутри нет узлов, расставлять нечего.".to_owned());
    }
    // Сначала внутренние Отделы: от их размера зависит место соседей.
    if parent.is_some() {
        for inner in level(app, parent.as_deref())
            .into_iter()
            .filter(|object| object.kind == NodeKind::Department)
        {
            tidy(app, &inner.id)?;
        }
    }
    place(app, parent.as_deref(), columns, &order)?;
    persistence::save_now_result(app)?;
    let placed = level(app, parent.as_deref());
    let ids: Vec<String> = placed
        .iter()
        .map(|object| object.id.clone())
        .chain(parent.clone())
        .collect();
    Ok(json!({
        "parent_id": parent,
        "objects": placed.iter().map(|object| json!({ "id": object.id, "at": [object.rect.x, object.rect.y] })).collect::<Vec<_>>(),
        "overlaps": overlaps(app, &ids),
        "saved": true,
    }))
}

/// Внутри вложенного Отдела порядок остаётся, исчезают только пустоты и наложения.
fn tidy(app: &mut PolygramApp, id: &str) -> Result<(), String> {
    let inside = level(app, Some(id));
    for inner in inside
        .iter()
        .filter(|object| object.kind == NodeKind::Department)
    {
        tidy(app, &inner.id)?;
    }
    place(
        app,
        Some(id),
        (inside.len() as f32).sqrt().ceil() as usize,
        &[],
    )
}

fn place(
    app: &mut PolygramApp,
    parent: Option<&str>,
    columns: usize,
    order: &[String],
) -> Result<(), String> {
    let mut nodes = level(app, parent);
    if nodes.is_empty() {
        return Ok(());
    }
    // Названные идут первыми, остальные — как стоят на карте.
    nodes.sort_by_key(|node| {
        (
            order
                .iter()
                .position(|id| *id == node.id)
                .unwrap_or(usize::MAX),
            node.rect.y,
            node.rect.x,
        )
    });
    let left = nodes
        .iter()
        .map(|node| node.rect.x)
        .min()
        .unwrap_or_default();
    let top = nodes
        .iter()
        .map(|node| node.rect.y)
        .min()
        .unwrap_or_default();
    let columns = columns.max(1);
    let width = |column: usize| {
        nodes
            .iter()
            .skip(column)
            .step_by(columns)
            .map(|node| node.rect.w)
            .max()
            .unwrap_or_default()
    };
    let widths: Vec<i32> = (0..columns).map(width).collect();
    let (mut commands, mut y) = (Vec::new(), top);
    for row in nodes.chunks(columns) {
        let mut x = left;
        for (node, width) in row.iter().zip(&widths) {
            let (dx, dy) = (x - node.rect.x, y - node.rect.y);
            commands.push(Command::MoveObject {
                object: node.id.clone(),
                at: [x, y],
            });
            // Содержимое Отдела едет вместе с ним.
            commands.extend(descendants(app, &node.id).into_iter().map(|child| {
                Command::MoveObject {
                    at: [child.rect.x + dx, child.rect.y + dy],
                    object: child.id,
                }
            }));
            x += width + GAP;
        }
        y += row.iter().map(|node| node.rect.h).max().unwrap_or_default() + GAP;
    }
    app.engine
        .apply_batch(Scope::Root, commands)
        .map_err(|(index, error)| format!("Перенос {} не удался: {error}", index + 1))?;
    app.sync_canvas_from_engine();
    Ok(())
}

/// Какие соседи по уровню перекрывают эти узлы.
pub(super) fn overlaps(app: &PolygramApp, ids: &[String]) -> Vec<JsonValue> {
    let objects = geometry_with_predictions(&app.canvas.objects, None, None).objects;
    let covers = |one: &Rect, other: &Rect| one.overlaps(other);
    let mut found = Vec::new();
    for (index, one) in objects.iter().enumerate() {
        for other in &objects[index + 1..] {
            if one.parent == other.parent
                && (ids.contains(&one.id) || ids.contains(&other.id))
                && covers(&one.rect, &other.rect)
            {
                found.push(json!([one.id, other.id]));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::commands::execute;
    use super::*;
    use crate::app::test_support::test_app;

    fn add(app: &mut PolygramApp, id: &str, kind: NodeKind, parent: Option<&str>, at: [i32; 2]) {
        app.apply_cmd(Command::AddObject {
            id: Some(id.to_owned()),
            name: id.to_owned(),
            kind,
            author: None,
            at: Some(at),
            parent: parent.map(str::to_owned),
            direction: None,
            icon: None,
            description: None,
        });
    }

    fn parent(app: &PolygramApp, id: &str) -> Option<String> {
        app.canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .parent
            .clone()
    }

    /// Так Поли переносила отделы в эфире: новое место вынимало их из «Polygram».
    #[test]
    fn a_new_place_keeps_the_node_in_its_department() {
        let (mut app, directory) = test_app("move_keeps_parent");
        add(&mut app, "company", NodeKind::Department, None, [0, 0]);
        add(&mut app, "work", NodeKind::Process, Some("company"), [2, 6]);
        execute(
            &mut app,
            "move_object",
            json!({ "object_id": "work", "at": [4, 8], "parent_id": null }),
        )
        .unwrap();
        assert_eq!(parent(&app, "work").as_deref(), Some("company"));
        assert!(execute(&mut app, "move_object", json!({ "object_id": "work" })).is_err());
        execute(
            &mut app,
            "move_object",
            json!({ "object_id": "work", "to_root": true }),
        )
        .unwrap();
        assert_eq!(parent(&app, "work"), None);
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_department_is_arranged_compactly_in_one_action() {
        let (mut app, directory) = test_app("arrange");
        add(&mut app, "company", NodeKind::Department, None, [0, 0]);
        for (index, id) in ["finance", "product", "leads", "sales"]
            .into_iter()
            .enumerate()
        {
            add(
                &mut app,
                id,
                NodeKind::Department,
                Some("company"),
                [index as i32 * 90, index as i32 * 3],
            );
            add(
                &mut app,
                &format!("{id}-work"),
                NodeKind::Process,
                Some(id),
                [index as i32 * 90 + 2, 10],
            );
        }
        let result = execute(
            &mut app,
            "arrange_objects",
            json!({ "parent_id": "company", "layout": "row", "order": ["sales", "finance"] }),
        )
        .unwrap();
        assert_eq!(result["overlaps"], json!([]));
        let mut row = level(&app, Some("company"));
        row.sort_by_key(|node| node.rect.x);
        assert_eq!(
            row.iter().map(|node| node.id.as_str()).collect::<Vec<_>>(),
            ["sales", "finance", "product", "leads"]
        );
        for pair in row.windows(2) {
            assert_eq!(pair[1].rect.x - pair[0].rect.x - pair[0].rect.w, GAP);
            assert_eq!(pair[1].rect.y, pair[0].rect.y);
        }
        for id in ["finance", "product", "leads", "sales"] {
            assert_eq!(parent(&app, id).as_deref(), Some("company"));
            let department = row.iter().find(|node| node.id == id).unwrap().rect;
            let work = level(&app, Some(id))[0].rect;
            assert!(
                work.x >= department.x && work.x + work.w <= department.x + department.w,
                "{id}: содержимое осталось позади"
            );
        }
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

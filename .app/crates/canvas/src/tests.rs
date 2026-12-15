use crate::{register_inter_fonts, Canvas, EntryGeom, NodeKind, ObjectGeom, StatusCode};
use egui::{Context, Pos2, Vec2};
use polygram_core::layout::Rect;
use polygram_core::DynamicState;

#[test]
fn reference_statuses_render_expanded_without_panics() {
    let mut canvas = Canvas::new();
    canvas
        .objects
        .push(dept("department", Rect::new(0, 0, 150, 100), None));
    let statuses = [
        StatusCode::Ok,
        StatusCode::Expected,
        StatusCode::Surplus,
        StatusCode::Expected,
        StatusCode::Surplus,
    ];
    let mut next_ix = 0;
    for (index, entry_count) in [1, 1, 1, 2].into_iter().enumerate() {
        let mut process = proc(
            &format!("process-{index}"),
            Rect::new(2 + index as i32 * 34, 8, 32, 11),
        );
        process.parent = Some("department".into());
        process.requests = (0..entry_count)
            .map(|_| {
                let ix = next_ix;
                next_ix += 1;
                EntryGeom {
                    ix,
                    name: format!("metric-{ix}"),
                    title: format!("Показатель {ix}"),
                    value: polygram_core::MetricValue::Number(12.5),
                    supplied: polygram_core::MetricValue::Null,
                    unit: "шт".into(),
                    description: String::new(),
                }
            })
            .collect();
        canvas.objects.push(process);
    }
    canvas.objects[3].results = vec![EntryGeom {
        ix: next_ix - 1,
        name: "surplus-result".into(),
        title: "Результат".into(),
        value: polygram_core::MetricValue::Number(15.0),
        supplied: polygram_core::MetricValue::Null,
        unit: "шт".into(),
        description: String::new(),
    }];
    let dynamic = DynamicState {
        status: statuses.into(),
        required: vec![polygram_core::MetricValue::Null; next_ix as usize],
        ..Default::default()
    };
    let selected: Vec<String> = canvas
        .objects
        .iter()
        .map(|object| object.id.clone())
        .collect();
    let context = Context::default();
    let mut raw = egui::RawInput::default();
    raw.screen_rect = Some(egui::Rect::from_min_size(
        Pos2::ZERO,
        Vec2::new(1800.0, 1000.0),
    ));
    let output = context.run_ui(raw, |ctx| {
        register_inter_fonts(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            canvas.paint(
                ui,
                &dynamic,
                None,
                &selected,
                None,
                true,
                &[],
                None,
                None,
                None,
            );
        });
    });
    output.drop_without_applying_deltas();
    assert_eq!(canvas.drag_metric_hotspots.len(), 6);
    assert_eq!(canvas.container_header_hotspots.len(), 8);
}

#[test]
fn covers_are_above_edges_and_ports_have_no_round_caps() {
    let mut canvas = Canvas::new();
    let mut source = proc("source", Rect::new(0, 0, 32, 11));
    source.results = vec![EntryGeom {
        ix: 0,
        name: "source-result".into(),
        title: "Результат".into(),
        value: polygram_core::MetricValue::Number(1.0),
        supplied: polygram_core::MetricValue::Null,
        unit: "шт".into(),
        description: String::new(),
    }];
    let mut target = proc("target", Rect::new(40, 0, 32, 11));
    target.requests = vec![EntryGeom {
        ix: 1,
        name: "target-request".into(),
        title: "Запрос".into(),
        value: polygram_core::MetricValue::Null,
        supplied: polygram_core::MetricValue::Null,
        unit: "шт".into(),
        description: String::new(),
    }];
    canvas.objects = vec![source, target];
    canvas.edges = vec![polygram_core::geometry::EdgeGeom {
        ix: 0,
        from: 0,
        to: 1,
    }];
    let port_radius = canvas.theme.port_radius * canvas.camera.zoom;
    let context = Context::default();
    let mut raw = egui::RawInput::default();
    raw.screen_rect = Some(egui::Rect::from_min_size(
        Pos2::ZERO,
        Vec2::new(1800.0, 1000.0),
    ));
    let mut output = context.run_ui(raw, |ctx| {
        register_inter_fonts(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            canvas.paint(
                ui,
                &DynamicState::default(),
                None,
                &[],
                None,
                true,
                &[],
                None,
                None,
                None,
            );
        });
    });

    let edge_paths: Vec<usize> = output
        .shapes
        .iter()
        .enumerate()
        .filter_map(|(index, clipped)| match &clipped.shape {
            egui::Shape::Path(path) if !path.closed && path.stroke.width > 0.0 => Some(index),
            _ => None,
        })
        .collect();
    let last_cover_mesh = output
        .shapes
        .iter()
        .rposition(|clipped| matches!(&clipped.shape, egui::Shape::Mesh(_)))
        .expect("covers must paint gradient meshes");
    assert!(!edge_paths.is_empty(), "edge path was not painted");
    assert!(
        edge_paths.iter().all(|index| *index < last_cover_mesh),
        "edges must be painted before covers: {edge_paths:?} vs {last_cover_mesh}"
    );
    assert!(
        !output.shapes.iter().any(|clipped| matches!(&clipped.shape,
            egui::Shape::Circle(circle) if (circle.radius - port_radius).abs() < 0.001)),
        "round port caps are not allowed"
    );
    output.drop_without_applying_deltas();
}

fn dept(id: &str, rect: Rect, parent: Option<&str>) -> ObjectGeom {
    ObjectGeom {
        ix: 0,
        id: id.to_owned(),
        name: id.to_owned(),
        kind: NodeKind::Department,
        rect,
        direction: None,
        requests: Vec::new(),
        results: Vec::new(),
        parent: parent.map(|parent| parent.to_owned()),
        icon: String::new(),
        description: String::new(),
    }
}

fn proc(id: &str, rect: Rect) -> ObjectGeom {
    ObjectGeom {
        ix: 0,
        id: id.to_owned(),
        name: id.to_owned(),
        kind: NodeKind::Process,
        rect,
        direction: None,
        requests: Vec::new(),
        results: Vec::new(),
        parent: None,
        icon: String::new(),
        description: String::new(),
    }
}

fn fix_ixs(objects: &mut Vec<ObjectGeom>) {
    for (index, object) in objects.iter_mut().enumerate() {
        object.ix = index as u32;
    }
}

fn screen_rect(object: &ObjectGeom) -> egui::Rect {
    let pos = egui::pos2(object.rect.x as f32 * 16.0, object.rect.y as f32 * 16.0);
    egui::Rect::from_min_size(pos, egui::Vec2::new(512.0, 300.0))
}

/// Историческая тестовая реплика pairwise-логики; производственный алгоритм
/// дополнительно покрыт непосредственными тестами в `paint::overlap`.
fn top_overlap_for(objects: &[ObjectGeom]) -> Vec<bool> {
    let mut is_top = vec![false; objects.len()];
    let process_indices: Vec<usize> = objects
        .iter()
        .enumerate()
        .filter(|(_, object)| object.kind == NodeKind::Process)
        .map(|(index, _)| index)
        .collect();
    for a in 0..process_indices.len() {
        for b in (a + 1)..process_indices.len() {
            let ia = process_indices[a];
            let ib = process_indices[b];
            if screen_rect(&objects[ia]).intersects(screen_rect(&objects[ib])) {
                let top = if ia > ib { ia } else { ib };
                is_top[top] = true;
            }
        }
    }
    is_top
}

#[test]
fn child_department_covered_by_non_hovered_parent() {
    let mut canvas = Canvas::new();
    canvas
        .objects
        .push(dept("d1", Rect::new(0, 0, 30, 30), None));
    canvas
        .objects
        .push(dept("d2", Rect::new(5, 5, 16, 16), Some("d1")));
    let d2 = &canvas.objects[1];

    assert!(canvas.department_covered_by_cover(None, d2, &[]));
    let pos = canvas.cell_to_screen(15, 15);
    assert!(!canvas.department_covered_by_cover(Some(pos), d2, &[]));
    assert!(!canvas.department_covered_by_cover(None, d2, &["d2".to_owned()]));
}

#[test]
fn top_level_department_not_covered() {
    let mut canvas = Canvas::new();
    canvas
        .objects
        .push(dept("d1", Rect::new(0, 0, 30, 30), None));
    let d1 = &canvas.objects[0];
    assert!(!canvas.department_covered_by_cover(None, d1, &[]));
}

#[test]
fn overlapping_processes_higher_index_is_top() {
    let mut canvas = Canvas::new();
    canvas.objects.push(proc("p1", Rect::new(0, 0, 16, 16)));
    canvas.objects.push(proc("p2", Rect::new(10, 10, 16, 16)));
    fix_ixs(&mut canvas.objects);
    let top = top_overlap_for(&canvas.objects);
    assert!(!top[0]);
    assert!(top[1]);
}

#[test]
fn non_overlapping_processes_no_top_overlap() {
    let mut canvas = Canvas::new();
    canvas.objects.push(proc("p1", Rect::new(0, 0, 16, 16)));
    canvas.objects.push(proc("p2", Rect::new(100, 100, 16, 16)));
    fix_ixs(&mut canvas.objects);
    let top = top_overlap_for(&canvas.objects);
    assert!(!top[0]);
    assert!(!top[1]);
}

#[test]
fn chain_overlaps_each_pair_top_is_higher_index() {
    let mut canvas = Canvas::new();
    canvas.objects.push(proc("p1", Rect::new(0, 0, 16, 16)));
    canvas.objects.push(proc("p2", Rect::new(10, 10, 16, 16)));
    canvas.objects.push(proc("p3", Rect::new(20, 20, 16, 16)));
    fix_ixs(&mut canvas.objects);
    let top = top_overlap_for(&canvas.objects);
    assert!(!top[0]);
    assert!(top[1]);
    assert!(top[2]);
}

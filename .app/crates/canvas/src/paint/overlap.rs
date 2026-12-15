use std::collections::{HashMap, HashSet};

use egui::{Rect, Vec2};
use polygram_core::DynamicState;

use crate::coordinates::cell_to_screen;
use crate::{Camera, NodeKind, ObjectGeom};

pub(super) fn overlap_flags(
    objects: &[ObjectGeom],
    dynamic: &DynamicState,
    camera: &Camera,
    cell_size: f32,
    drag_visual: Option<(Vec2, &HashSet<String>)>,
    suppress_overlap: bool,
) -> Vec<bool> {
    let mut is_overlap = vec![false; objects.len()];
    if suppress_overlap {
        return is_overlap;
    }

    let mut has_real_overlap = vec![false; objects.len()];
    for (ia, oa) in objects.iter().enumerate() {
        if oa.kind != NodeKind::Process {
            continue;
        }
        let rect_a = screen_rect_of(oa, dynamic, camera, cell_size, drag_visual);
        for (ib, ob) in objects.iter().enumerate() {
            if ia == ib {
                continue;
            }
            if ob.kind == NodeKind::Department && oa.parent.as_deref() == Some(ob.id.as_str()) {
                continue;
            }
            let rect_b = screen_rect_of(ob, dynamic, camera, cell_size, drag_visual);
            if rect_a.intersects(rect_b) {
                has_real_overlap[ia] = true;
                break;
            }
        }
    }

    let mut adjacency = vec![Vec::new(); objects.len()];
    for (ia, oa) in objects.iter().enumerate() {
        if oa.kind != NodeKind::Process || !has_real_overlap[ia] {
            continue;
        }
        let rect_a = screen_rect_of(oa, dynamic, camera, cell_size, drag_visual);
        for (ib, ob) in objects.iter().enumerate() {
            if ia == ib || ob.kind != NodeKind::Process || !has_real_overlap[ib] {
                continue;
            }
            let rect_b = screen_rect_of(ob, dynamic, camera, cell_size, drag_visual);
            if rect_a.intersects(rect_b) {
                adjacency[ia].push(ib);
                adjacency[ib].push(ia);
            }
        }
    }

    let mut visited = vec![false; objects.len()];
    for start in 0..objects.len() {
        if visited[start] || !has_real_overlap[start] {
            continue;
        }
        let mut component = Vec::new();
        let mut queue = vec![start];
        visited[start] = true;
        while let Some(index) = queue.pop() {
            component.push(index);
            for &neighbor in &adjacency[index] {
                if !visited[neighbor] {
                    visited[neighbor] = true;
                    queue.push(neighbor);
                }
            }
        }
        if let Some(&top) = component.iter().max() {
            is_overlap[top] = true;
        }
    }
    is_overlap
}

fn screen_rect_of(
    object: &ObjectGeom,
    dynamic: &DynamicState,
    camera: &Camera,
    cell_size: f32,
    drag_visual: Option<(Vec2, &HashSet<String>)>,
) -> Rect {
    let mut screen_pos = cell_to_screen(camera, cell_size, object.rect.x, object.rect.y);
    if let Some((shift, ids)) = &drag_visual {
        if ids.contains(&object.id) {
            screen_pos += *shift;
        }
    }
    let zoom = camera.zoom;
    let cell_px = cell_size * zoom;
    match object.kind {
        NodeKind::Process => Rect::from_min_size(
            screen_pos,
            Vec2::new(
                512.0 * zoom,
                crate::paint::object::process_total_height(object, dynamic, zoom, 512.0 * zoom),
            ),
        ),
        _ => Rect::from_min_size(
            screen_pos,
            Vec2::new(
                object.rect.w as f32 * cell_px,
                object.rect.h as f32 * cell_px,
            ),
        ),
    }
}

pub(super) fn overlap_targets(
    objects: &[ObjectGeom],
    overlap_notifications: &[(String, i32, i32)],
) -> HashMap<usize, (i32, i32)> {
    let mut targets = HashMap::new();
    for (object_id, target_x, target_y) in overlap_notifications {
        if let Some(index) = objects.iter().position(|object| object.id == *object_id) {
            targets.insert(index, (*target_x, *target_y));
        }
    }
    targets
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_core::layout::Rect as GridRect;

    fn process(id: &str, x: i32, y: i32) -> ObjectGeom {
        ObjectGeom {
            ix: 0,
            id: id.to_owned(),
            name: id.to_owned(),
            kind: NodeKind::Process,
            rect: GridRect::new(x, y, 16, 16),
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: None,
            icon: String::new(),
            description: String::new(),
        }
    }

    #[test]
    fn connected_overlap_component_marks_only_top_process() {
        let objects = vec![
            process("p1", 0, 0),
            process("p2", 10, 10),
            process("p3", 20, 20),
        ];
        let flags = overlap_flags(
            &objects,
            &DynamicState::default(),
            &Camera::new(),
            16.0,
            None,
            false,
        );
        assert_eq!(flags, vec![false, false, true]);
    }

    #[test]
    fn suppressed_overlap_marks_nothing() {
        let objects = vec![process("p1", 0, 0), process("p2", 10, 10)];
        let flags = overlap_flags(
            &objects,
            &DynamicState::default(),
            &Camera::new(),
            16.0,
            None,
            true,
        );
        assert_eq!(flags, vec![false, false]);
    }
}

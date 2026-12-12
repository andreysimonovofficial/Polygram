use std::collections::HashSet;

use crate::{Direction, EdgeGeom, ObjectGeom};

pub(super) fn highlighted_entries(
    objects: &[ObjectGeom],
    edges: &[EdgeGeom],
    highlighted_metric: Option<&(String, Direction, String)>,
) -> HashSet<u32> {
    let mut highlighted = HashSet::new();
    let Some((object_id, direction, name)) = highlighted_metric else {
        return highlighted;
    };
    let clicked_ix = objects.iter().find_map(|object| {
        if object.id != *object_id {
            return None;
        }
        let entries = match direction {
            Direction::Request => &object.requests,
            Direction::Result => &object.results,
        };
        entries
            .iter()
            .find(|entry| entry.name == *name)
            .map(|entry| entry.ix)
    });
    if let Some(ix) = clicked_ix {
        highlighted.insert(ix);
        for edge in edges {
            if edge.from == ix {
                highlighted.insert(edge.to);
            } else if edge.to == ix {
                highlighted.insert(edge.from);
            }
        }
    }
    highlighted
}

use crate::{NodeKind, ObjectGeom};

/// Вычислить экранную ширину непосредственного родительского отдела процесса.
pub(crate) fn parent_department_screen_width(
    object: &ObjectGeom,
    objects: &[ObjectGeom],
    cell_px: f32,
) -> Option<f32> {
    let parent_id = object.parent.as_deref()?;
    objects
        .iter()
        .find(|candidate| {
            candidate.kind == NodeKind::Department && candidate.id.as_str() == parent_id
        })
        .map(|parent| parent.rect.w as f32 * cell_px)
}

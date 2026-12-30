use super::state::MenuActions;
use crate::app::PolygramApp;

/// Показатель под правой кнопкой важнее объекта, на котором он лежит.
pub(super) fn apply_metric(app: &mut PolygramApp, actions: &MenuActions) {
    let Some(target) = app.menu.metric.clone() else {
        return;
    };
    if actions.edit_metric {
        app.open_metric(&target);
    }
    if actions.delete_objects {
        let _ =
            crate::app::actions::delete_metric_request(app, &target.object_id, &target.entry_id);
    }
}

pub(super) fn apply_primary(app: &mut PolygramApp, actions: &MenuActions) {
    if actions.rename {
        if let Some(id) = &app.menu.object {
            let current_name = app
                .canvas
                .objects
                .iter()
                .find(|object| object.id == *id)
                .map(|object| object.name.clone())
                .unwrap_or_default();
            let is_process = app.canvas.objects.iter().any(|object| {
                object.id == *id && object.kind == polygram_core::types::NodeKind::Process
            });
            if is_process {
                app.dialogs.edit_target = Some(id.clone());
                app.dialogs.edit_input = current_name;
            } else {
                app.rename.target = Some(id.clone());
                app.rename.input = current_name;
            }
        }
        app.menu.position = None;
    }
    if actions.add_metric_request {
        if let Some(id) = app.menu.object.clone() {
            app.open_new_metric(&id, polygram_core::types::Direction::Request);
        }
        app.menu.position = None;
    }
    if actions.add_metric_result {
        if let Some(id) = app.menu.object.clone() {
            app.open_new_metric(&id, polygram_core::types::Direction::Result);
        }
        app.menu.position = None;
    }
    if actions.open_cover_modal {
        if let Some(id) = &app.menu.object {
            let object = app.canvas.objects.iter().find(|object| object.id == *id);
            if matches!(
                object.map(|object| object.kind),
                Some(polygram_core::types::NodeKind::Process)
                    | Some(polygram_core::types::NodeKind::Department)
            ) {
                app.dialogs.cover_modal_open = true;
                app.dialogs.cover_modal_object = Some(id.clone());
                app.dialogs.cover_modal_icon =
                    object.map(|object| object.icon.clone()).unwrap_or_default();
                app.dialogs.cover_modal_scrolled = false;
            }
        }
        app.menu.position = None;
    }
}

pub(super) fn apply_secondary(app: &mut PolygramApp, actions: &MenuActions) {
    if actions.delete_objects && app.menu.metric.is_none() {
        if let Some(target) = app.menu.object.clone() {
            let object_ids = if app.selected_objects.contains(&target) {
                app.selected_objects.clone()
            } else {
                vec![target]
            };
            let _ = crate::app::actions::delete_objects_request(app, object_ids);
        }
        app.menu.position = None;
        app.menu.object = None;
    }
}

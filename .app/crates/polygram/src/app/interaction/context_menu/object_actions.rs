use polygram_core::runtime::Published;

use super::super::container_menu;
use super::state::MenuActions;
use crate::app::PolygramApp;

pub(super) fn apply_primary(
    app: &mut PolygramApp,
    published: &Published,
    theme: polygram_canvas::Theme,
    actions: &MenuActions,
) {
    if actions.rename {
        if let Some(id) = &app.right_click_object {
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
                app.rename_target = Some(id.clone());
                app.rename_input = current_name;
            }
        }
        app.right_click = None;
    }
    if actions.add_metric_request {
        if let Some(id) = &app.right_click_object {
            let count = app
                .canvas
                .objects
                .iter()
                .find(|object| object.id == *id)
                .map(|object| object.requests.len())
                .unwrap_or(0);
            app.dialogs.add_metric_defaults(
                id.clone(),
                polygram_core::types::Direction::Request,
                count,
            );
        }
        app.right_click = None;
    }
    if actions.add_metric_result {
        if let Some(id) = &app.right_click_object {
            let count = app
                .canvas
                .objects
                .iter()
                .find(|object| object.id == *id)
                .map(|object| object.results.len())
                .unwrap_or(0);
            app.dialogs.add_metric_defaults(
                id.clone(),
                polygram_core::types::Direction::Result,
                count,
            );
        }
        app.right_click = None;
    }
    if actions.open_metrics {
        if let Some(id) = &app.right_click_object {
            app.dialogs.container_menu_target = Some(id.clone());
            container_menu::handle_container_menu_dialog(app, published, theme);
        }
        app.right_click = None;
    }
    if actions.open_cover_modal {
        if let Some(id) = &app.right_click_object {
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
        app.right_click = None;
    }
}

pub(super) fn apply_secondary(app: &mut PolygramApp, actions: &MenuActions) {
    if actions.delete_objects {
        if let Some(target) = app.right_click_object.clone() {
            let object_ids = if app.selected_objects.contains(&target) {
                app.selected_objects.clone()
            } else {
                vec![target]
            };
            let _ = crate::app::actions::delete_objects_request(app, object_ids);
        }
        app.right_click = None;
        app.right_click_object = None;
    }
    if actions.open_search {
        app.search.open();
        app.right_click = None;
        app.right_click_object = None;
    }
}

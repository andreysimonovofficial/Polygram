use polygram_core::id_allocator::allocate_id;
use polygram_core::runtime::Published;

use super::super::{create_process, placement};
use super::state::MenuActions;
use crate::app::log::LogCategory;
use crate::app::PolygramApp;

pub(super) fn apply_submenu_create(
    app: &mut PolygramApp,
    published: &Published,
    actions: &MenuActions,
) {
    if actions.submenu_create_process {
        if let Some(pos) = app.menu.position {
            create_process::create_process_at(app, pos, None, published);
        }
        app.menu.position = None;
    }
    if actions.submenu_create_department {
        if let Some(pos) = app.menu.position {
            create_department_at(app, pos, None, true, published);
        }
        app.menu.position = None;
    }
}

pub(super) fn apply_main_create(
    app: &mut PolygramApp,
    published: &Published,
    actions: &MenuActions,
) {
    if actions.create_department {
        if let Some(pos) = app.menu.position {
            create_department_at(app, pos, None, true, published);
        }
        app.menu.position = None;
    }
    if actions.create_process {
        if let Some(pos) = app.menu.position {
            create_process::create_process_at(app, pos, None, published);
        }
        app.menu.position = None;
    }
    if actions.create_process_in_department {
        if let Some(pos) = app.menu.position {
            create_process::create_process_at(app, pos, app.menu.object.clone(), published);
        }
        app.menu.position = None;
        app.menu.object = None;
    }
    if actions.create_department_in_department {
        if let Some(pos) = app.menu.position {
            if let Some(department_id) = app.menu.object.clone() {
                create_department_at(app, pos, Some(department_id), false, published);
            }
        }
        app.menu.position = None;
        app.menu.object = None;
    }
}

fn create_department_at(
    app: &mut PolygramApp,
    pos: egui::Pos2,
    parent: Option<String>,
    with_gap: bool,
    published: &Published,
) {
    let (mut cx, mut cy) = app.canvas.screen_to_cell(pos);
    if with_gap {
        (cx, cy) = placement::cell_with_one_cell_gap(&app.canvas.objects, cx, cy, 34, 34);
    }
    let existing_ids: Vec<String> = app
        .canvas
        .objects
        .iter()
        .map(|object| object.id.clone())
        .collect();
    let id = allocate_id(&existing_ids);
    let name = format!("Отдел {}", app.engine.hierarchy().object_count() + 1);
    app.apply_cmd(polygram_core::Command::AddObject {
        id: Some(id.clone()),
        name: name.clone(),
        kind: polygram_core::types::NodeKind::Department,
        at: Some([cx, cy]),
        parent: parent.clone(),
        direction: None,
        author: None,
        icon: None,
        description: None,
    });
    let message = if let Some(department_id) = parent {
        format!(
            "Создан Отдел «{}» в клетке ({},{}), размер 34×34, родитель {}",
            name, cx, cy, department_id
        )
    } else {
        format!(
            "Создан Отдел «{}» в клетке ({},{}), размер 34×34",
            name, cx, cy
        )
    };
    app.log_event(
        LogCategory::State,
        "create_object",
        Some(&id),
        message,
        None,
        None,
        true,
    );
    super::super::overlap_notification::compute_and_set_notifications(
        app,
        &[id.clone()],
        published,
    );
}

use super::super::ContextSubmenu;
use super::state::MenuActions;
use crate::app::PolygramApp;

pub(super) fn apply_view_and_session(
    app: &mut PolygramApp,
    ctx: &egui::Context,
    actions: &MenuActions,
) {
    if let Some(fullscreen) = actions.change_fullscreen {
        app.set_fullscreen(ctx, fullscreen);
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
    }
    if actions.exit_application {
        PolygramApp::close_application(ctx);
    }
    if actions.restart_application {
        app.restart_application(ctx);
    }
}

pub(super) fn apply_settings(app: &mut PolygramApp, actions: &MenuActions) {
    if actions.open_settings {
        app.open_last_settings();
    }
}

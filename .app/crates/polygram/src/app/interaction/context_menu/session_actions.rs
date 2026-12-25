use super::super::ContextSubmenu;
use super::state::MenuActions;
use crate::app::log::LogCategory;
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
    if actions.submenu_settings_sources {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.sources.open();
    }
    if actions.submenu_settings_backups {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.open_backups_window();
    }
    if actions.submenu_settings_updates {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.updates.window_open = true;
    }
    if actions.submenu_settings_experiments {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.experiments_open = true;
    }
    if actions.submenu_settings_claude {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.claude.open_connect();
    }
    if actions.submenu_settings_log {
        app.right_click = None;
        app.context_submenu = ContextSubmenu::None;
        app.log_panel_open = true;
        app.log_event(
            LogCategory::Ui,
            "log_panel_open",
            None,
            "Боковая панель лога открыта".to_owned(),
            None,
            None,
            true,
        );
    }
}

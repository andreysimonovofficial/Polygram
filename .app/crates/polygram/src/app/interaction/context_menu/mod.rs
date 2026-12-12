mod close;
mod command_submenu;
mod create_submenu;
mod creation_actions;
mod items;
mod layout;
mod logging;
mod main_menu;
mod object_actions;
mod session_actions;
mod state;
mod submenu;

use polygram_core::runtime::Published;

use crate::app::interaction::overlap_notification::ScreenCellBounds;
use crate::app::PolygramApp;

use state::MenuActions;

/// Контекстное меню по правой кнопке мыши на холсте.
pub fn context_menu(
    app: &mut PolygramApp,
    ctx: &egui::Context,
    published: &Published,
    theme: polygram_canvas::Theme,
    _screen_bounds: &ScreenCellBounds,
) {
    let Some(pos) = app.right_click else {
        return;
    };
    if app.right_click_metric.is_some() {
        super::metric_menu::render_menu(app, ctx, published);
        return;
    }

    let items = items::menu_items(app);
    let mut actions = MenuActions::default();
    logging::log_open(app);
    let output = main_menu::render_main_menu(app, ctx, pos, theme, &items, &mut actions);
    submenu::render_submenu(app, ctx, theme, &items, &output, &mut actions);

    // Порядок применения действий сохранён от исходной монолитной реализации.
    session_actions::apply_view_and_session(app, ctx, &actions);
    creation_actions::apply_submenu_create(app, published, &actions);
    session_actions::apply_settings(app, &actions);
    creation_actions::apply_main_create(app, published, &actions);
    object_actions::apply_primary(app, published, theme, &actions);
    close::update_close_flag(app, ctx, &output.item_rects, &mut actions);
    object_actions::apply_secondary(app, &actions);
    close::finish(app, &output, &actions);
}

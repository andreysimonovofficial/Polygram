use super::super::ContextSubmenu;
use super::items::MenuItem;
use super::layout::{hovering_trigger, submenu_position};
use super::state::{MainMenuOutput, MenuActions};
use crate::app::PolygramApp;

pub(super) fn render_submenu(
    app: &mut PolygramApp,
    ctx: &egui::Context,
    theme: polygram_canvas::Theme,
    items: &[MenuItem],
    output: &MainMenuOutput,
    actions: &mut MenuActions,
) {
    let submenu_pos = submenu_position(app.context_submenu, items, output, &theme);
    let hovering_create = hovering_trigger(
        output.hover_pos,
        &output.item_rects,
        items,
        "Создать",
        submenu_pos.x,
    );
    let hovering_view = hovering_trigger(
        output.hover_pos,
        &output.item_rects,
        items,
        "Вид",
        submenu_pos.x,
    );
    let hovering_session = hovering_trigger(
        output.hover_pos,
        &output.item_rects,
        items,
        "Сеанс",
        submenu_pos.x,
    );
    let hovering_settings = hovering_trigger(
        output.hover_pos,
        &output.item_rects,
        items,
        "Настройки",
        submenu_pos.x,
    );

    match app.context_submenu {
        ContextSubmenu::Create => super::create_submenu::render_create_submenu(
            app,
            ctx,
            submenu_pos,
            theme,
            actions,
            hovering_view,
            hovering_session,
            hovering_settings,
        ),
        ContextSubmenu::View | ContextSubmenu::Session | ContextSubmenu::Settings => {
            super::command_submenu::render_command_submenu(
                app,
                ctx,
                submenu_pos,
                theme,
                actions,
                hovering_create,
                hovering_view,
                hovering_session,
                hovering_settings,
            );
        }
        ContextSubmenu::None => {}
    }
}

use super::super::ContextSubmenu;
use super::state::{MainMenuOutput, MenuActions};
use crate::app::log::LogCategory;
use crate::app::PolygramApp;

pub(super) fn update_close_flag(
    app: &PolygramApp,
    ctx: &egui::Context,
    item_rects: &[egui::Rect],
    actions: &mut MenuActions,
) {
    if !app.menu.just_opened && ctx.input(|input| input.pointer.any_click()) {
        let pointer_pos = ctx.input(|input| input.pointer.hover_pos());
        let clicked_in_menu = pointer_pos.map_or(false, |position| {
            item_rects.iter().any(|rect| rect.contains(position))
        });
        if !clicked_in_menu {
            actions.close = true;
        }
    }

    let modifiers = ctx.input(|input| input.modifiers);
    let any_modifier = modifiers.ctrl || modifiers.alt || modifiers.shift || modifiers.command;
    if !app.menu.just_opened
        && !any_modifier
        && ctx.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
        })
    {
        actions.close = true;
    }
}

pub(super) fn finish(app: &mut PolygramApp, output: &MainMenuOutput, actions: &MenuActions) {
    if output.need_clamp {
        app.menu.position = Some(output.clamped_pos);
    }
    if actions.close {
        app.menu.position = None;
        app.menu.metric = None;
        app.menu.submenu = ContextSubmenu::None;
        app.log_event(
            LogCategory::Ui,
            "context_menu_close",
            None,
            "Контекстное меню закрыто".to_owned(),
            None,
            None,
            true,
        );
    }
    // Закрытое меню узел не держит: иначе он остаётся выделенным и его перенос отменяется.
    if app.menu.position.is_none() {
        app.menu.object = None;
    }
    app.menu.just_opened = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_app;

    #[test]
    fn close_wins_over_clamp_and_resets_menu_state() {
        let (mut app, directory) = test_app("context_menu_close");
        app.menu.position = Some(egui::pos2(10.0, 10.0));
        app.menu.submenu = ContextSubmenu::Session;
        app.menu.object = Some("7".to_owned());
        app.menu.just_opened = true;
        let output = MainMenuOutput {
            item_rects: Vec::new(),
            need_clamp: true,
            clamped_pos: egui::pos2(20.0, 30.0),
            max_width: 100.0,
            hover_pos: None,
        };
        let actions = MenuActions {
            close: true,
            ..Default::default()
        };

        finish(&mut app, &output, &actions);

        assert_eq!(app.menu.position, None);
        assert_eq!(app.menu.object, None);
        assert_eq!(app.menu.submenu, ContextSubmenu::None);
        assert!(!app.menu.just_opened);
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove context menu test directory");
    }
}

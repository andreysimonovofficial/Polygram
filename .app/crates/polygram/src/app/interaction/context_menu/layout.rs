use super::super::ContextSubmenu;
use super::items::MenuItem;
use super::state::MainMenuOutput;

pub(super) fn submenu_position(
    submenu: ContextSubmenu,
    items: &[MenuItem],
    output: &MainMenuOutput,
    theme: &polygram_canvas::Theme,
) -> egui::Pos2 {
    const SUBMENU_GAP: f32 = 8.0;
    let submenu_trigger_y = match submenu {
        ContextSubmenu::Create => items.iter().position(|(item, _)| *item == "Создать"),
        ContextSubmenu::View => items.iter().position(|(item, _)| *item == "Вид"),
        ContextSubmenu::Session => items.iter().position(|(item, _)| *item == "Сеанс"),
        ContextSubmenu::Settings => items.iter().position(|(item, _)| *item == "Настройки"),
        ContextSubmenu::None => None,
    }
    .and_then(|idx| output.item_rects.get(idx))
    .map(|rect| rect.min.y)
    .unwrap_or(output.clamped_pos.y);

    egui::pos2(
        output.clamped_pos.x + output.max_width + SUBMENU_GAP,
        submenu_trigger_y - theme.menu_frame_margin.top as f32,
    )
}

pub(super) fn hovering_trigger(
    hover_pos: Option<egui::Pos2>,
    item_rects: &[egui::Rect],
    items: &[MenuItem],
    trigger: &str,
    submenu_x: f32,
) -> bool {
    hover_pos.map_or(false, |position| {
        item_rects
            .iter()
            .zip(items.iter())
            .any(|(rect, (item, _))| {
                if *item != trigger {
                    return false;
                }
                let extended =
                    egui::Rect::from_min_max(rect.min, egui::pos2(submenu_x, rect.max.y));
                extended.contains(position)
            })
    })
}

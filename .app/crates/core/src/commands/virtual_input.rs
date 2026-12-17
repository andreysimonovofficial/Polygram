use crate::{command::Command, engine::Engine, error::Result};

use super::advance;

pub(super) fn try_exec(
    engine: &mut Engine,
    command: &Command,
) -> Option<Result<crate::command::Applied>> {
    match command {
        Command::VirtualMouseMove { x, y } => {
            engine.virtual_input.target_x = *x as f32;
            engine.virtual_input.target_y = *y as f32;
        }
        Command::VirtualMouseDown { button } => match button {
            0 => engine.virtual_input.mouse_left_pressed = true,
            1 => engine.virtual_input.mouse_right_pressed = true,
            _ => {}
        },
        Command::VirtualMouseUp { button } => match button {
            0 => {
                engine.virtual_input.mouse_left_pressed = false;
                engine.virtual_input.target_x = 0.0;
                engine.virtual_input.target_y = 0.0;
            }
            1 => {
                engine.virtual_input.mouse_right_pressed = false;
                engine.virtual_input.target_x = 0.0;
                engine.virtual_input.target_y = 0.0;
            }
            _ => {}
        },
        Command::VirtualMouseDownMiddle => {
            engine.virtual_input.mouse_middle_pressed = true;
        }
        Command::VirtualMouseUpMiddle => {
            engine.virtual_input.mouse_middle_pressed = false;
        }
        Command::VirtualKeyDown { key } => {
            if !engine.virtual_input.keyboard_keys.contains(key) {
                engine.virtual_input.keyboard_keys.push(key.clone());
            }
        }
        Command::VirtualKeyUp { key } => {
            engine
                .virtual_input
                .keyboard_keys
                .retain(|current| current != key);
        }
        Command::VirtualWheel { delta_x, delta_y } => {
            engine.virtual_input.wheel_delta = (*delta_x, *delta_y);
        }
        Command::VirtualDrag {
            object_id,
            to_x,
            to_y,
        } => {
            engine.virtual_input.drag_target = Some(object_id.clone());
            engine.virtual_input.drag_to = Some((*to_x as f32, *to_y as f32));
        }
        Command::VirtualKeyboardType { text } => {
            engine.virtual_input.keyboard_text = text.clone();
        }
        Command::VirtualDrawShape { kind, x2, y2 } => {
            engine.virtual_input.draw_shape = Some((*kind, *x2 as f32, *y2 as f32));
        }
        Command::VirtualMouseCurve { x, y, cx, cy } => {
            engine.virtual_input.target_x = *x as f32;
            engine.virtual_input.target_y = *y as f32;
            engine.virtual_input.curve_control_x = *cx as f32;
            engine.virtual_input.curve_control_y = *cy as f32;
        }
        Command::VirtualMousePath { points } => {
            engine.virtual_input.path_points =
                points.iter().map(|(x, y)| (*x as f32, *y as f32)).collect();
            engine.virtual_input.path_index = 0;
        }
        _ => return None,
    }
    Some(Ok(advance(engine)))
}

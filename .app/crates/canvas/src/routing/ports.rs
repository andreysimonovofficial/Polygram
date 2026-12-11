//! Порты строк Процесса в той же геометрии, что и отрисовка.

use polygram_core::types::Direction;

use super::model::Side;
use crate::paint::constants::{
    GROUP_GAP_PX, GROUP_LABEL_H_PX, PROCESS_BODY_BOTTOM_PX, PROCESS_BODY_LEFT_PX,
    PROCESS_BODY_RIGHT_PX, PROCESS_BODY_TOP_PX, PROCESS_CARD_W_PX, PROCESS_HEADER_H_PX, ROW_GAP_PX,
    ROW_H_PX,
};

fn container_height_px(n: usize) -> f32 {
    let rows = n.max(1) as f32;
    GROUP_LABEL_H_PX + ROW_GAP_PX + rows * ROW_H_PX + (rows - 1.0) * ROW_GAP_PX
}

/// Размер карточки Процесса при масштабе 1.
pub fn card_size_px(n_req: usize, n_res: usize) -> (f32, f32) {
    let height = PROCESS_HEADER_H_PX
        + PROCESS_BODY_TOP_PX
        + container_height_px(n_req)
        + GROUP_GAP_PX
        + container_height_px(n_res)
        + PROCESS_BODY_BOTTOM_PX;
    (PROCESS_CARD_W_PX, height)
}

/// Смещение порта от левого верхнего угла карточки.
pub fn row_port_px(n_req: usize, dir: Direction, row: usize, side: Side) -> (f32, f32) {
    let x = match side {
        Side::Left => PROCESS_BODY_LEFT_PX,
        Side::Right => PROCESS_CARD_W_PX - PROCESS_BODY_RIGHT_PX,
    };
    let request_top = PROCESS_HEADER_H_PX + PROCESS_BODY_TOP_PX;
    let container_top = match dir {
        Direction::Request => request_top,
        Direction::Result => request_top + container_height_px(n_req) + GROUP_GAP_PX,
    };
    let y = container_top
        + GROUP_LABEL_H_PX
        + ROW_GAP_PX
        + row as f32 * (ROW_H_PX + ROW_GAP_PX)
        + ROW_H_PX / 2.0;
    (x, y)
}

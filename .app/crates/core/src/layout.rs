//! Хранилище 3 — Архитектура графа: где что стоит на сетке.

use crate::types::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const Q: i32 = 4;
pub const NODE_W: u16 = 30;

const BUCKET: i32 = 16;
const AUTO_PITCH_X: i32 = 30;
const AUTO_PITCH_Y: i32 = 30;
const AUTO_COLUMNS: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    #[inline]
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
    #[inline]
    pub fn overlaps_with_buffer(&self, o: &Rect, buffer_quanta: i32) -> bool {
        let l1 = self.x * Q - buffer_quanta;
        let r1 = (self.x + self.w) * Q + buffer_quanta;
        let l2 = o.x * Q - buffer_quanta;
        let r2 = (o.x + o.w) * Q + buffer_quanta;
        let t1 = self.y * Q - buffer_quanta;
        let b1 = (self.y + self.h) * Q + buffer_quanta;
        let t2 = o.y * Q - buffer_quanta;
        let b2 = (o.y + o.h) * Q + buffer_quanta;
        l1 < r2 && l2 < r1 && t1 < b2 && t2 < b1
    }
}

pub fn footprint_for(kind: NodeKind, n_req: usize, n_out: usize) -> (u16, u16) {
    fn group_height(n: usize) -> f32 {
        let rows = n.max(1) as f32;
        13.2 + 4.0 + rows * 31.2 + (rows - 1.0) * 4.0
    }

    match kind {
        NodeKind::Process => {
            let height = 45.25 + 10.0 + 12.0 + 10.0 + group_height(n_req) + group_height(n_out);
            (32, (height / 16.0).ceil() as u16)
        }
        NodeKind::Department => (NODE_W, (1 + n_req.max(n_out).max(29)) as u16),
        NodeKind::Container => (31, 4), // 496×64 px при cell_size=16px
        NodeKind::Metric => (31, 2),    // 496×32 px при cell_size=16px
    }
}

#[derive(Clone, Debug, Default)]
struct SpatialGrid {
    buckets: HashMap<(i32, i32), Vec<u32>>,
    positions: HashMap<u32, Vec<((i32, i32), usize)>>,
}

fn bucket_range(r: &Rect) -> (i32, i32, i32, i32) {
    (
        r.x.div_euclid(BUCKET),
        r.y.div_euclid(BUCKET),
        (r.x + r.w - 1).div_euclid(BUCKET),
        (r.y + r.h - 1).div_euclid(BUCKET),
    )
}

impl SpatialGrid {
    fn insert(&mut self, id: u32, r: &Rect) {
        let (bx0, by0, bx1, by1) = bucket_range(r);
        let mut recs = Vec::with_capacity(((bx1 - bx0 + 1) * (by1 - by0 + 1)) as usize);
        for by in by0..=by1 {
            for bx in bx0..=bx1 {
                let key = (bx, by);
                let v = self.buckets.entry(key).or_default();
                let idx = v.len();
                v.push(id);
                recs.push((key, idx));
            }
        }
        self.positions.insert(id, recs);
    }

    fn remove(&mut self, id: u32, _r: &Rect) {
        let recs = match self.positions.remove(&id) {
            Some(r) => r,
            None => return,
        };
        for (key, idx) in recs {
            let _last = {
                let v = self.buckets.get_mut(&key).expect("bucket exists");
                let last = v.len() - 1;
                if idx != last {
                    let moved = v[last];
                    if let Some(mrecs) = self.positions.get_mut(&moved) {
                        for rec in mrecs.iter_mut() {
                            if rec.0 == key && rec.1 == last {
                                rec.1 = idx;
                                break;
                            }
                        }
                    }
                }
                last
            };
            {
                let v = self.buckets.get_mut(&key).expect("bucket exists");
                v.swap_remove(idx);
            }
            if self.buckets.get(&key).map_or(true, |v| v.is_empty()) {
                self.buckets.remove(&key);
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub(crate) rect: Vec<Rect>,
    pub(crate) placed: Vec<bool>,
    grid: SpatialGrid,
    auto_slot: u32,
}

impl Layout {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ensure(&mut self, objects: usize) {
        if self.rect.len() < objects {
            self.rect.resize(objects, Rect::new(0, 0, 0, 0));
            self.placed.resize(objects, false);
        }
    }

    #[inline]
    pub fn rect_of(&self, o: ObjectIx) -> Rect {
        self.rect[o.idx()]
    }

    #[inline]
    pub fn is_placed(&self, o: ObjectIx) -> bool {
        self.placed[o.idx()]
    }

    pub fn is_free(&self, r: &Rect, ignore: Option<ObjectIx>) -> bool {
        let padded = Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2);
        let (bx0, by0, bx1, by1) = bucket_range(&padded);
        for by in by0..=by1 {
            for bx in bx0..=bx1 {
                if let Some(v) = self.grid.buckets.get(&(bx, by)) {
                    for &id in v {
                        if Some(ObjectIx(id)) == ignore {
                            continue;
                        }
                        if self.rect[id as usize].overlaps_with_buffer(r, 2) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    pub fn objects_overlapping(&self, r: &Rect, ignore: Option<ObjectIx>, out: &mut Vec<u32>) {
        out.clear();
        let padded = Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2);
        let (bx0, by0, bx1, by1) = bucket_range(&padded);
        for by in by0..=by1 {
            for bx in bx0..=bx1 {
                if let Some(v) = self.grid.buckets.get(&(bx, by)) {
                    for &id in v {
                        if Some(ObjectIx(id)) != ignore
                            && self.rect[id as usize].overlaps_with_buffer(r, 2)
                        {
                            out.push(id);
                        }
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    pub fn place(&mut self, o: ObjectIx, r: Rect) {
        debug_assert!(!self.placed[o.idx()]);
        self.rect[o.idx()] = r;
        self.placed[o.idx()] = true;
        self.grid.insert(o.0, &r);
    }

    pub fn unplace(&mut self, o: ObjectIx) {
        if self.placed[o.idx()] {
            let r = self.rect[o.idx()];
            self.grid.remove(o.0, &r);
            self.placed[o.idx()] = false;
        }
    }

    pub fn replace(&mut self, o: ObjectIx, r: Rect) {
        self.unplace(o);
        self.place(o, r);
    }

    /// Найти ближайшую свободную клетку spiral-ом от (cx, cy) в клетках сетки.
    /// Возвращает клетку с минимальным квадратом расстояния от (cx, cy), в которую
    /// объект размером w×h клеток можно разместить без пересечения с другими
    /// объектами (`ignore` исключается из проверки). Поиск ведётся кольцами
    /// radius = 1..=max_radius; внутри кольца выбирается ближайшая к центру
    /// клетка, поэтому объект не улетает в сторону, а сдвигается на минимально
    /// возможное расстояние.
    pub fn find_free_near(
        &self,
        w: i32,
        h: i32,
        cx: i32,
        cy: i32,
        ignore: Option<ObjectIx>,
        max_radius: i32,
    ) -> Option<(i32, i32)> {
        let free = |x: i32, y: i32| self.is_free(&Rect::new(x, y, w, h), ignore);
        if free(cx, cy) {
            return Some((cx, cy));
        }
        let mut best: Option<((i32, i32), i32)> = None; // (клетка, dist_sq)
        for r in 1..=max_radius {
            let mut ring_best: Option<((i32, i32), i32)> = None;
            // Верхняя и нижняя стороны кольца (включая углы).
            for dx in -r..=r {
                for y in [cy - r, cy + r] {
                    if free(cx + dx, y) {
                        let d = dx * dx + r * r;
                        if ring_best.map_or(true, |(_, bd)| d < bd) {
                            ring_best = Some(((cx + dx, y), d));
                        }
                    }
                }
            }
            // Левая и правая стороны кольца (углы уже проверены выше).
            for dy in (-r + 1)..r {
                for x in [cx - r, cx + r] {
                    if free(x, cy + dy) {
                        let d = r * r + dy * dy;
                        if ring_best.map_or(true, |(_, bd)| d < bd) {
                            ring_best = Some(((x, cy + dy), d));
                        }
                    }
                }
            }
            if let Some((cell, d)) = ring_best {
                if best.map_or(true, |(_, bd)| d < bd) {
                    best = Some((cell, d));
                }
                // Клетки любого следующего кольца находятся на расстоянии не
                // ближе (r+1)^2. Если наша лучшая клетка уже ближе или равна
                // этому порогу, дальше искать не нужно.
                if d <= (r + 1) * (r + 1) {
                    return Some(cell);
                }
            }
        }
        best.map(|(c, _)| c)
    }

    pub fn find_free_in_parent(&self, parent: ObjectIx, w: i32, h: i32) -> Option<(i32, i32)> {
        let pr = self.rect_of(parent);
        let inner_y = pr.y + 2;
        let inner_h = pr.h.saturating_sub(2);
        let max_y = (inner_y + inner_h - h).max(inner_y);
        let max_x = (pr.x + pr.w - w).max(pr.x);
        for y in inner_y..max_y {
            for x in pr.x..max_x {
                if self.is_free(&Rect::new(x, y, w, h), Some(parent)) {
                    return Some((x, y));
                }
            }
        }
        None
    }

    pub fn next_auto_slot(&mut self, w: i32, h: i32) -> (i32, i32) {
        loop {
            let s = self.auto_slot;
            self.auto_slot += 1;
            let gx = (s % AUTO_COLUMNS) as i32 * AUTO_PITCH_X;
            let gy = (s / AUTO_COLUMNS) as i32 * AUTO_PITCH_Y;
            if self.is_free(&Rect::new(gx, gy, w, h), None) {
                return (gx, gy);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ObjectIx;

    fn layout_with(objects: Vec<(ObjectIx, Rect)>) -> Layout {
        let mut layout = Layout::new();
        layout.ensure(objects.len());
        for (ix, r) in objects {
            layout.place(ix, r);
        }
        layout
    }

    #[test]
    fn find_free_near_returns_center_when_free() {
        let layout = layout_with(vec![]);
        assert_eq!(layout.find_free_near(1, 1, 10, 10, None, 5), Some((10, 10)));
    }

    #[test]
    fn find_free_near_returns_nearest_by_distance_not_spiral_order() {
        // Центральная клетка (10,10) занята. Ближайшие свободные клетки — на
        // расстоянии 2: (10,8), (8,10), (12,10), (10,12). В старом спиральном
        // порядке первой свободной клеткой кольца r=2 был угол (8,8) на
        // расстоянии sqrt(8)≈2.83; правильный ответ — клетка на расстоянии 2.
        let layout = layout_with(vec![(ObjectIx(0), Rect::new(10, 10, 1, 1))]);
        let result = layout.find_free_near(1, 1, 10, 10, None, 20);
        assert!(result.is_some());
        let (x, y) = result.unwrap();
        let dist_sq = (x - 10) * (x - 10) + (y - 10) * (y - 10);
        assert_eq!(
            dist_sq, 4,
            "ожидалась ближайшая клетка на расстоянии 2, получен ({x},{y})"
        );
    }

    #[test]
    fn process_footprint_tracks_css_rows() {
        assert_eq!(footprint_for(NodeKind::Process, 0, 0), (32, 11));
        assert_eq!(footprint_for(NodeKind::Process, 1, 1), (32, 11));
        assert_eq!(footprint_for(NodeKind::Process, 4, 4), (32, 25));
        assert_eq!(footprint_for(NodeKind::Container, 1, 0), (31, 4));
        assert_eq!(footprint_for(NodeKind::Metric, 0, 0), (31, 2));
    }
}

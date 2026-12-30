//! Экспериментальное построение: линии учитывают друг друга.
//!
//! Правило основателя: обход; если он длиннее вдвое — пересечение; в крайнем случае — наслоение.
//! Карточки линия обходит всегда, как и в обычном построении.

use polygram_core::layout::Rect;

use super::model::{Pt, Quality, Route, Terminal, U};
use super::obstacles;
use super::router::{region, TIERS};
use super::search::search_between;

/// Параллельные линии ближе половины клетки на глаз сливаются в одну.
const GAP: i32 = U / 2;
/// Во сколько раз обход может быть длиннее обычного пути.
const DETOUR: i64 = 2;
/// Поля окна поиска (клетки): дальний обход всё равно длиннее вдвое.
const LANE_MARGINS: [i32; 3] = [4, 12, 40];

/// Отрезки уже построенных линий.
pub struct Lines {
    segments: Vec<(Pt, Pt)>,
    may_cross: bool,
}

impl Lines {
    fn new<'a>(routes: impl Iterator<Item = &'a [Pt]>) -> Self {
        let segments = routes
            .flat_map(|points| points.windows(2).map(|pair| (pair[0], pair[1])))
            .collect();
        Self {
            segments,
            may_cross: false,
        }
    }

    /// Колонки и ряды рядом с чужими линиями: по ним проходит обход (клетки).
    pub(super) fn tracks(&self) -> (Vec<i32>, Vec<i32>) {
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for (a, b) in &self.segments {
            let (track, at) = if a.x == b.x {
                (&mut xs, a.x)
            } else {
                (&mut ys, a.y)
            };
            // Ближайшие клетки по обе стороны, где зазор уже соблюдён.
            track.extend([(at - GAP).div_euclid(U), -(-(at + GAP)).div_euclid(U)]);
        }
        (xs, ys)
    }

    /// Закрывает рёбра сетки, по которым нельзя идти из-за чужих линий.
    /// `hblock` — рёбра вдоль рядов, `vblock` — вдоль колонок.
    pub(super) fn mark(&self, xs: &[i32], ys: &[i32], hblock: &mut [bool], vblock: &mut [bool]) {
        let nx = xs.len();
        for (a, b) in &self.segments {
            if a.y == b.y {
                self.mark_one(
                    a.y,
                    a.x.min(b.x),
                    a.x.max(b.x),
                    ys,
                    xs,
                    |row, column, along| {
                        if along {
                            hblock[row * (nx - 1) + column] = true;
                        } else {
                            vblock[row * nx + column] = true;
                        }
                    },
                );
            } else {
                self.mark_one(
                    a.x,
                    a.y.min(b.y),
                    a.y.max(b.y),
                    xs,
                    ys,
                    |column, row, along| {
                        if along {
                            vblock[row * nx + column] = true;
                        } else {
                            hblock[row * (nx - 1) + column] = true;
                        }
                    },
                );
            }
        }
    }

    /// Отрезок на высоте `at` от `lo` до `hi`: `across` — линии сетки поперёк него по высоте,
    /// `along` — точки сетки вдоль него.
    fn mark_one(
        &self,
        at: i32,
        lo: i32,
        hi: i32,
        across: &[i32],
        along: &[i32],
        mut block: impl FnMut(usize, usize, bool),
    ) {
        let first = across.partition_point(|&line| line * U <= at - GAP);
        let last = across.partition_point(|&line| line * U < at + GAP);
        // Рёбра [i, i + 1], строго пересекающие отрезок по длине.
        let from = along
            .partition_point(|&point| point * U <= lo)
            .saturating_sub(1);
        let to = along
            .partition_point(|&point| point * U < hi)
            .min(along.len() - 1);
        for line in first..last {
            for edge in from..to {
                if along[edge + 1] * U > lo {
                    block(line, edge, true);
                }
            }
        }
        if self.may_cross {
            return;
        }
        // Поперечные рёбра, задевающие отрезок, в том числе его концы.
        let from = across
            .partition_point(|&line| line * U < at)
            .saturating_sub(1);
        let to = across
            .partition_point(|&line| line * U <= at)
            .min(across.len() - 1);
        let points = along.partition_point(|&point| point * U < lo)
            ..along.partition_point(|&point| point * U <= hi);
        for point in points {
            for edge in from..to {
                if across[edge + 1] * U >= at {
                    block(edge, point, false);
                }
            }
        }
    }

    /// Горизонталь на высоте `y` между `xa` и `xb` (субклетки) мешает чужим линиям.
    pub(super) fn blocks_h(&self, y: i32, xa: i32, xb: i32) -> bool {
        let (lo, hi) = (xa.min(xb), xa.max(xb));
        lo < hi
            && self.segments.iter().any(|(a, b)| {
                if a.y == b.y {
                    (a.y - y).abs() < GAP && a.x.min(b.x) < hi && lo < a.x.max(b.x)
                } else {
                    !self.may_cross
                        && lo <= a.x
                        && a.x <= hi
                        && a.y.min(b.y) <= y
                        && y <= a.y.max(b.y)
                }
            })
    }

    /// Вертикаль на колонке `x` между `ya` и `yb` (субклетки) мешает чужим линиям.
    pub(super) fn blocks_v(&self, x: i32, ya: i32, yb: i32) -> bool {
        let (lo, hi) = (ya.min(yb), ya.max(yb));
        lo < hi
            && self.segments.iter().any(|(a, b)| {
                if a.x == b.x {
                    (a.x - x).abs() < GAP && a.y.min(b.y) < hi && lo < a.y.max(b.y)
                } else {
                    !self.may_cross
                        && lo <= a.y
                        && a.y <= hi
                        && a.x.min(b.x) <= x
                        && x <= a.x.max(b.x)
                }
            })
    }

    fn conflicts(&self, points: &[Pt]) -> bool {
        points.windows(2).any(|pair| {
            let (a, b) = (pair[0], pair[1]);
            if a.y == b.y {
                self.blocks_h(a.y, a.x, b.x)
            } else {
                self.blocks_v(a.x, a.y, b.y)
            }
        })
    }

    /// Оставляет линии, которые могут помешать пути внутри окна (клетки).
    fn near(&self, window: &Rect) -> Self {
        let (x0, y0) = (window.x * U, window.y * U);
        let (x1, y1) = (x0 + window.w * U, y0 + window.h * U);
        let segments = self
            .segments
            .iter()
            .filter(|(a, b)| {
                a.x.min(b.x) <= x1 && x0 <= a.x.max(b.x) && a.y.min(b.y) <= y1 && y0 <= a.y.max(b.y)
            })
            .copied()
            .collect();
        Self {
            segments,
            may_cross: self.may_cross,
        }
    }
}

/// Перестраивает обычный маршрут `base` с учётом уже построенных линий `others`.
pub fn route<'a>(
    cards: &[(u32, Rect)],
    src: &Terminal,
    dst: &Terminal,
    base: Route,
    others: impl Iterator<Item = &'a [Pt]>,
) -> Route {
    let mut lines = Lines::new(others);
    if base.quality == Quality::Fallback {
        return base;
    }
    let longest = base.length() * DETOUR;
    for may_cross in [false, true] {
        lines.may_cross = may_cross;
        if !lines.conflicts(&base.points) {
            return base;
        }
        for (clear, stub, quality) in TIERS {
            let obs = obstacles::build(cards, src, dst, clear);
            for margin in LANE_MARGINS {
                let near = lines.near(&region(src, dst, margin + 2));
                let Some(found) = search_between(&obs, src, dst, stub, margin, false, Some(&near))
                else {
                    continue;
                };
                if !may_cross && found.len > longest {
                    continue;
                }
                return Route {
                    src_side: found.src_side,
                    dst_side: found.dst_side,
                    points: found.points,
                    quality,
                    region: region(src, dst, margin),
                };
            }
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marked_edges_match_the_direct_check() {
        let line = [
            Pt::new(35, 50),
            Pt::new(96, 50),
            Pt::new(96, 144),
            Pt::new(160, 144),
            Pt::new(160, 20),
        ];
        let xs: Vec<i32> = vec![0, 2, 3, 5, 6, 7, 9, 10, 12];
        let ys: Vec<i32> = vec![-1, 1, 2, 3, 4, 8, 9, 10, 13];
        let (nx, ny) = (xs.len(), ys.len());
        for may_cross in [false, true] {
            let mut lines = Lines::new([line.as_slice()].into_iter());
            lines.may_cross = may_cross;
            let mut hblock = vec![false; ny * (nx - 1)];
            let mut vblock = vec![false; (ny - 1) * nx];
            lines.mark(&xs, &ys, &mut hblock, &mut vblock);
            for b in 0..ny {
                for a in 0..nx - 1 {
                    let direct = lines.blocks_h(ys[b] * U, xs[a] * U, xs[a + 1] * U);
                    assert_eq!(hblock[b * (nx - 1) + a], direct, "h {a} {b} {may_cross}");
                }
            }
            for b in 0..ny - 1 {
                for a in 0..nx {
                    let direct = lines.blocks_v(xs[a] * U, ys[b] * U, ys[b + 1] * U);
                    assert_eq!(vblock[b * nx + a], direct, "v {a} {b} {may_cross}");
                }
            }
        }
    }
}

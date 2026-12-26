//! Финализация ревизии: пересчёт значений и статусов.

use crate::engine::Engine;

const FORMULA_PASSES: usize = 32;

pub fn finish(engine: &mut Engine) {
    let mut changes = Vec::new();
    engine.vals.recompute_all(&engine.hier, &mut changes);
    // Формула может брать значение другой формулы, поэтому несколько проходов.
    // Предел останавливает круг через связи между Процессами.
    for _ in 0..FORMULA_PASSES {
        if !engine.recompute_formulas() {
            break;
        }
        engine.vals.recompute_all(&engine.hier, &mut changes);
    }
    engine.vals.settle(&engine.hier, &mut changes);
    engine.rev += 1;
    engine.geo_rev += 1;
}

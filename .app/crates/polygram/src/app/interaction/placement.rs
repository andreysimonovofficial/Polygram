use polygram_core::{geometry::ObjectGeom, Rect};

/// Вычислить клетку размещения нового объекта с отступом в одну клетку
/// от существующих объектов.
/// Возвращает исходную клетку клика, если подходящей клетки с отступом не
/// найти — наложение разрешено по умолчанию, уведомление покажется отдельно
/// после создания.
pub(crate) fn cell_with_one_cell_gap(
    objects: &[ObjectGeom],
    cx: i32,
    cy: i32,
    w: i32,
    h: i32,
) -> (i32, i32) {
    let free = |x: i32, y: i32| -> bool {
        let padded = Rect::new(x - 1, y - 1, w + 2, h + 2);
        objects.iter().all(|o| !padded.overlaps(&o.rect))
    };
    if free(cx, cy) {
        return (cx, cy);
    }
    // Spiral-поиск ближайшей клетки с отступом в одну клетку от всех объектов.
    for radius in 1..=200 {
        for dx in -radius..=radius {
            if free(cx + dx, cy - radius) {
                return (cx + dx, cy - radius);
            }
            if free(cx + dx, cy + radius) {
                return (cx + dx, cy + radius);
            }
        }
        for dy in (-radius + 1)..radius {
            if free(cx - radius, cy + dy) {
                return (cx - radius, cy + dy);
            }
            if free(cx + radius, cy + dy) {
                return (cx + radius, cy + dy);
            }
        }
    }
    (cx, cy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_core::types::NodeKind;

    fn test_object(id: &str, rect: Rect, kind: NodeKind) -> ObjectGeom {
        ObjectGeom {
            ix: 0,
            id: id.to_owned(),
            name: id.to_owned(),
            kind,
            rect,
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: None,
            icon: String::new(),
            description: String::new(),
        }
    }

    #[test]
    fn cell_with_one_cell_gap_keeps_one_cell_distance() {
        let objects = vec![test_object(
            "o1",
            Rect::new(10, 10, 34, 34),
            NodeKind::Department,
        )];
        let (cx, cy) = cell_with_one_cell_gap(&objects, 44, 10, 34, 34);
        let padded = Rect::new(cx - 1, cy - 1, 34 + 2, 34 + 2);
        assert!(
            objects.iter().all(|o| !padded.overlaps(&o.rect)),
            "должен оставаться отступ в одну клетку от существующего объекта"
        );
    }

    #[test]
    fn cell_with_one_cell_gap_uses_free_cell_as_is() {
        let objects: Vec<ObjectGeom> = Vec::new();
        assert_eq!(
            cell_with_one_cell_gap(&objects, 100, 100, 34, 34),
            (100, 100)
        );
    }
}

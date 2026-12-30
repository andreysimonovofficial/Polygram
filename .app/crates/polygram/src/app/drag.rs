//! Локальное состояние и жизненный цикл перетаскивания объектов.
//! Отвечает за:
//! - начало/конец/отмену драга объектов и группы выделенных;
//! - плавное визуальное перемещение во время драга (rect привязан к сетке,
//!   визуально сдвигается на фракцию клетки);
//! - привязку к сетке при сбросе (Drop);
//! - драг контейнера/показателя как объекта.
//!
//! Декомпозирован по модулям:
//! - `free_cell`       — поиск свободной клетки внутри отдела
//! - `container_drag`  — драг контейнера/показателя как объекта

use std::collections::HashSet;

use crate::app::interaction::place_object::PlaceObjectConfirmData;
use crate::app::log::LogCategory;
use crate::app::PolygramApp;
use egui::{Pos2, Rect, Vec2};
use polygram_core::{
    geometry::ObjectGeom,
    layout::Rect as CoreRect,
    runtime::Published,
    types::{Direction, NodeKind},
    Command,
};

mod objects;

pub(crate) mod container_drag;
pub(crate) mod free_cell;

/// Что сейчас тянут мышью.
#[derive(Default)]
pub struct DragState {
    pub(crate) objects: Vec<String>,
    pub(crate) offsets: Vec<(f32, f32)>,
    pub(crate) start_screen: Option<Pos2>,
    pub(crate) start_cells: Vec<(i32, i32)>,
    pub(crate) over: Option<String>,
    pub(crate) drop_target: Option<String>,
    pub(crate) ghost: Option<(i32, i32)>,
    pub(crate) object_dir: Option<polygram_core::types::ContainerDirection>,
    pub(crate) visual_copy: Option<crate::app::DragVisualCopy>,
    pub(crate) metric_source: Option<(String, Direction, String)>,
    pub(crate) metric_start: Option<Pos2>,
    /// Фракционное смещение для плавной отрисовки drag без изменения сеточной геометрии.
    pub(crate) visual_offset: Option<(f32, f32)>,
    pub(crate) visual_ids: HashSet<String>,
}

/// Найти свободную клетку внутри отдела для размещения объекта размером w×h клеток.
/// Поиск ограничивается внутренней областью отдела (под шапкой, между детьми).
pub(crate) fn find_free_cell_in_dept_local(
    objects: &[ObjectGeom],
    dept_id: &str,
    w: i32,
    h: i32,
    exclude_id: &str,
) -> Option<(i32, i32)> {
    let dept = objects
        .iter()
        .find(|o| o.id == dept_id && o.kind == NodeKind::Department)?;
    // Внутренняя область отдела: отступ 1 клетка по бокам, шапка занимает верхнюю строку.
    let inner_x0 = dept.rect.x + 1;
    let inner_y0 = dept.rect.y + 2;
    let inner_x1 = dept.rect.x + dept.rect.w - 1;
    let inner_y1 = dept.rect.y + dept.rect.h - 1;
    if inner_x1 < inner_x0 + w || inner_y1 < inner_y0 + h {
        return None;
    }
    // Сначала пробуем клетки рядом с верхним левым углу внутренней области, по строкам.
    for y in inner_y0..=inner_y1.saturating_sub(h) {
        for x in inner_x0..=inner_x1.saturating_sub(w) {
            let r = CoreRect::new(x, y, w, h);
            let free = objects
                .iter()
                .all(|o| o.id == exclude_id || o.id == dept_id || !o.rect.overlaps(&r));
            if free {
                return Some((x, y));
            }
        }
    }
    None
}

impl PolygramApp {
    /// Экранный прямоугольник объекта (тот же, что используется для жёлтой пунктирной рамки):
    /// Процесс — карточка 512 × динамическая высота; прочие виды — рамка в пикселях экрана.
    pub(crate) fn object_screen_rect(&self, obj: &ObjectGeom, published: &Published) -> egui::Rect {
        let zoom = self.canvas.camera.zoom;
        let screen_pos = self.canvas.cell_to_screen(obj.rect.x, obj.rect.y);
        match obj.kind {
            NodeKind::Process => {
                let card_w = 512.0 * zoom;
                let card_h = polygram_canvas::paint::object::process_total_height(
                    obj,
                    &published.dynamic,
                    zoom,
                    card_w,
                );
                egui::Rect::from_min_size(screen_pos, egui::Vec2::new(card_w, card_h))
            }
            _ => {
                let r = &obj.rect;
                egui::Rect::from_min_size(
                    screen_pos,
                    egui::Vec2::new(
                        r.w as f32 * self.canvas.cell_px(),
                        r.h as f32 * self.canvas.cell_px(),
                    ),
                )
            }
        }
    }

    /// Пересекается ли экранный прямоугольник `obj` с экранным прямоугольником
    /// любого другого объекта. Это триггер жёлтой пунктирной рамки и уведомления
    /// о наложении: источник истины — рамка, где рамка, там и уведомление.
    ///
    /// Исключение: пересечение с любым отделом-предком `obj` (не только прямым
    /// родителем, а всей цепочкой предков) не считается наложением — объект
    /// внутри вложенного подотдела легально находится внутри всех своих
    /// предков-отделов, и пересечение с ними не блокируется уведомлением
    /// и жёлтой рамкой.
    pub(crate) fn screen_rect_overlaps_any(&self, exclude_id: &str, obj: &ObjectGeom) -> bool {
        let published = self.published();
        let rect = self.object_screen_rect(obj, &published);
        self.canvas.objects.iter().any(|o| {
            o.id != exclude_id
                && !(o.kind == NodeKind::Department && self.is_ancestor_of(o.id.as_str(), obj))
                && !(obj.kind == NodeKind::Department
                    && o.parent.as_deref() == Some(obj.id.as_str()))
                && rect.intersects(self.object_screen_rect(o, &published))
        })
    }

    /// Является ли `dept_id` предком `obj` по цепочке `parent` (включая прямую).
    /// Копия показателя, созданная перетаскиванием, сохраняет его название, тип и единицу.
    pub(crate) fn keep_metric_identity(
        &self,
        commands: &mut [Command],
        source: &str,
        side: Direction,
    ) {
        for command in commands {
            let Command::AddMetricEntry {
                id: Some(id),
                metric_def,
                name,
                ..
            } = command
            else {
                continue;
            };
            let Ok((_, entry)) = self.engine.find_entry_in_direction(source, id, side) else {
                continue;
            };
            let hierarchy = self.engine.hierarchy();
            *metric_def = hierarchy
                .metric_def(hierarchy.object_metric(entry).metric_def)
                .ext_id
                .clone();
            let own = self
                .canvas
                .objects
                .iter()
                .filter(|object| object.id == source)
                .flat_map(|object| {
                    if side == Direction::Request {
                        &object.requests
                    } else {
                        &object.results
                    }
                });
            if let Some(metric) = own.into_iter().find(|metric| metric.name == *id) {
                *name = metric.title.clone();
            }
        }
    }

    fn is_ancestor_of(&self, dept_id: &str, obj: &ObjectGeom) -> bool {
        let mut parent = obj.parent.as_deref();
        while let Some(pid) = parent {
            if pid == dept_id {
                return true;
            }
            parent = self
                .canvas
                .objects
                .iter()
                .find(|o| o.id == pid)
                .and_then(|o| o.parent.as_deref());
        }
        false
    }

    /// Найти горячую зону показателя под заданной экранной позицией.
    pub(crate) fn drag_metric_under(&self, pos: Pos2) -> Option<(String, Direction, String)> {
        for (id, dir, name, rect) in &self.canvas.drag_metric_hotspots {
            if rect.contains(pos) {
                return Some((id.clone(), *dir, name.clone()));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use crate::app::test_support::test_app;
    use polygram_core::{Command, NodeKind};

    /// Значение из подключения, ответ агента или карта с сервера приходят и посреди перетаскивания.
    #[test]
    fn a_change_from_outside_does_not_throw_the_dragged_process_back() {
        let (mut app, directory) = test_app("drag_outside_change");
        let add = |id: &str, kind, parent: Option<&str>| Command::AddObject {
            id: Some(id.to_owned()),
            name: id.to_owned(),
            kind,
            author: None,
            at: Some([0, 0]),
            parent: parent.map(str::to_owned),
            direction: None,
            icon: None,
            description: None,
        };
        app.apply_cmd(add("7", NodeKind::Process, None));
        let place = |app: &crate::app::PolygramApp| {
            let object = app
                .canvas
                .objects
                .iter()
                .find(|object| object.id == "7")
                .unwrap();
            (object.rect.x, object.rect.y)
        };
        let start = place(&app);
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let grab = app.canvas.cell_to_screen(start.0, start.1);
        app.start_drag_objects(vec!["7".to_owned()], grab);
        let goal = app.canvas.cell_to_screen(start.0 + 9, start.1 + 4);
        app.update_drag_objects(goal);
        let moved = place(&app);
        assert_eq!(moved, (start.0 + 9, start.1 + 4));

        app.apply_cmd(add("8", NodeKind::Process, None));
        assert_eq!(
            place(&app),
            moved,
            "процесс прыгнул назад посреди перетаскивания"
        );
        app.end_drag_objects();
        assert_eq!(place(&app), moved);
        let saved = app.engine.geometry();
        let saved = saved
            .objects
            .iter()
            .find(|object| object.id == "7")
            .unwrap();
        assert_eq!((saved.rect.x, saved.rect.y), moved, "новое место сохранено");

        // Отменённое перетаскивание возвращает процесс туда, откуда его взяли.
        app.start_drag_objects(vec!["7".to_owned()], goal);
        app.update_drag_objects(grab);
        app.apply_cmd(add("9", NodeKind::Process, None));
        app.cancel_drag();
        assert_eq!(place(&app), moved);
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

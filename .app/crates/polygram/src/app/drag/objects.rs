//! Перенос Отделов и Процессов по карте.

use super::*;

impl PolygramApp {
    /// Начать перетаскивание одного объекта или группы выделенных объектов.
    /// Если кликнутый объект уже в выделении — тащит всю группу (как в Figma),
    /// иначе — только этот объект.
    pub(crate) fn start_drag_objects(&mut self, ids: Vec<String>, screen_pos: Pos2) {
        let mut drag = DragState {
            start_screen: Some(screen_pos),
            visual_ids: ids.iter().cloned().collect(),
            ..DragState::default()
        };
        let (x, y) = self.cell_under(screen_pos);
        for object in ids.iter().filter_map(|id| self.object(id)) {
            drag.offsets
                .push((x - object.rect.x as f32, y - object.rect.y as f32));
            drag.start_cells.push((object.rect.x, object.rect.y));
        }
        drag.objects = ids;
        // Показатель тянут отдельно от узла.
        drag.visual_copy = self.drag.visual_copy.take();
        drag.metric_source = self.drag.metric_source.take();
        drag.metric_start = self.drag.metric_start.take();
        self.drag = drag;
        let names: Vec<String> = self
            .drag
            .objects
            .iter()
            .map(|id| {
                let kind = self
                    .object(id)
                    .map(|object| format!("{:?}", object.kind))
                    .unwrap_or_default();
                format!("{id} {kind}{}", self.parents_text(id))
            })
            .collect();
        self.log_event(
            LogCategory::Ui,
            "drag_start",
            None,
            format!("Начато перетаскивание объектов: {}", names.join(", ")),
            None,
            None,
            true,
        );
    }

    /// Очистить состояние драга без сброса позиций объектов.
    /// Используется после успешного apply_batch, когда позиции уже применены.
    pub(crate) fn clear_drag_state(&mut self) {
        let metric = (
            self.drag.metric_source.take(),
            self.drag.metric_start.take(),
        );
        self.drag = DragState {
            metric_source: metric.0,
            metric_start: metric.1,
            ..DragState::default()
        };
    }

    /// Сбросить состояние драга и вернуть объекты на исходные позиции
    /// (используется при отмене драга — открытии диалога или возврате на место).
    pub(crate) fn cancel_drag(&mut self) {
        self.put_back();
        self.clear_drag_state();
    }

    fn put_back(&mut self) {
        for (id, start) in self.drag.objects.iter().zip(&self.drag.start_cells) {
            if let Some(object) = self
                .canvas
                .objects
                .iter_mut()
                .find(|object| object.id == *id)
            {
                (object.rect.x, object.rect.y) = *start;
            }
        }
    }

    fn object(&self, id: &str) -> Option<&ObjectGeom> {
        self.canvas.objects.iter().find(|object| object.id == id)
    }

    /// Клетка карты под точкой экрана, с дробной частью.
    fn cell_under(&self, screen: Pos2) -> (f32, f32) {
        let camera = &self.canvas.camera;
        let cell = |place: f32, offset: f32| (place / camera.zoom - offset) / self.canvas.cell_size;
        (
            cell(screen.x, camera.offset.x),
            cell(screen.y, camera.offset.y),
        )
    }

    /// Самый вложенный Отдел под курсором: рамка родителя охватывает и все внутренние.
    pub(crate) fn department_under(&self, cursor: Pos2, dragged: &[String]) -> Option<String> {
        let cell = self.canvas.cell_px();
        self.canvas
            .objects
            .iter()
            .filter(|object| object.kind == NodeKind::Department && !dragged.contains(&object.id))
            .map(|object| {
                (
                    object,
                    Rect::from_min_size(
                        self.canvas.cell_to_screen(object.rect.x, object.rect.y),
                        Vec2::new(object.rect.w as f32, object.rect.h as f32) * cell,
                    ),
                )
            })
            .filter(|(_, rect)| rect.contains(cursor))
            .min_by(|(_, one), (_, other)| one.area().total_cmp(&other.area()))
            .map(|(object, _)| object.id.clone())
    }

    /// Куда попадёт узел: Отдел под курсором или Отдел Процесса, над которым его держат.
    fn drop_place(&self, cursor: Pos2) -> Option<String> {
        self.department_under(cursor, &self.drag.objects)
            .or_else(|| {
                let (x, y) = self.cell_under(cursor);
                let (x, y) = (x.round() as i32, y.round() as i32);
                let inside = |rect: &CoreRect| {
                    x >= rect.x && x < rect.x + rect.w && y >= rect.y && y < rect.y + rect.h
                };
                let under = self.canvas.objects.iter().find(|object| {
                    !self.drag.objects.contains(&object.id) && inside(&object.rect)
                })?;
                under
                    .parent
                    .clone()
                    .filter(|_| under.kind == NodeKind::Process)
            })
    }

    /// Применить текущую позицию курсора ко всем перетаскиваемым объектам
    /// (привязка к клеткам). Отдел тащит своих детей, не входящих в группу.
    pub(crate) fn update_drag_objects(&mut self, cursor: Pos2) {
        if self.drag.objects.is_empty() {
            return;
        }
        self.drag.over = self.drop_place(cursor);
        // rect остаётся привязанным к сетке (целые клетки) для логики и сброса;
        // визуальное плавное смещение хранится отдельно и применяется при отрисовке.
        let (x, y) = self.cell_under(cursor);
        let mut visual_offset = None;
        let mut visual_ids: HashSet<String> = self.drag.objects.iter().cloned().collect();
        for (id, offset) in self.drag.objects.iter().zip(&self.drag.offsets) {
            let smooth = (x - offset.0, y - offset.1);
            let target = (smooth.0.round() as i32, smooth.1.round() as i32);
            visual_offset.get_or_insert((smooth.0 - target.0 as f32, smooth.1 - target.1 as f32));
            let Some(dragged) = self
                .canvas
                .objects
                .iter_mut()
                .find(|object| object.id == *id)
            else {
                continue;
            };
            let (dx, dy) = (target.0 - dragged.rect.x, target.1 - dragged.rect.y);
            (dragged.rect.x, dragged.rect.y) = target;
            if dragged.kind == NodeKind::Department {
                for child in self.canvas.objects.iter_mut().filter(|object| {
                    object.parent.as_ref() == Some(id) && !self.drag.objects.contains(&object.id)
                }) {
                    child.rect.x += dx;
                    child.rect.y += dy;
                    visual_ids.insert(child.id.clone());
                }
            }
        }
        self.drag.visual_offset = visual_offset;
        self.drag.visual_ids = visual_ids;
    }

    /// Завершить перетаскивание: каждый сдвинутый узел остаётся там, где его отпустили.
    /// Один узел над чужим Отделом сначала спрашивает, поместить ли его внутрь.
    ///
    /// Уведомление о наложении и жёлтая рамка считаются после этого по одному и тому же
    /// правилу: пересекаются ли экранные прямоугольники узлов.
    pub(crate) fn end_drag_objects(&mut self) {
        // Мышь отпустили: дальше место узла решает карта.
        self.drag.start_screen = None;
        if self.drag.objects.is_empty() || self.ask_to_place() {
            return;
        }
        let mut commands = Vec::new();
        for (id, start) in self.drag.objects.iter().zip(&self.drag.start_cells) {
            let Some(object) = self
                .object(id)
                .filter(|object| (object.rect.x, object.rect.y) != *start)
            else {
                continue;
            };
            let place = |object: &ObjectGeom| Command::MoveObject {
                object: object.id.clone(),
                at: [object.rect.x, object.rect.y],
            };
            commands.push(place(object));
            // Отдел перевозит детей, не входящих в группу.
            if object.kind == NodeKind::Department {
                commands.extend(
                    self.canvas
                        .objects
                        .iter()
                        .filter(|child| {
                            child.parent.as_ref() == Some(id)
                                && !self.drag.objects.contains(&child.id)
                        })
                        .map(place),
                );
            }
        }
        let names: Vec<String> = self
            .drag
            .objects
            .iter()
            .map(|id| format!("{id}{}", self.parents_text(id)))
            .collect();
        let names = names.join(", ");
        if commands.is_empty() {
            self.put_back();
            self.log_event(
                LogCategory::Ui,
                "drag_cancel",
                None,
                format!("Перетаскивание отменено для объектов: {names}"),
                None,
                None,
                true,
            );
        } else {
            self.apply_batch(commands);
            self.log_event(
                LogCategory::State,
                "move_object",
                None,
                format!("Объекты перемещены: {names}"),
                None,
                None,
                true,
            );
        }
        self.clear_drag_state();
    }

    /// `true` — узел держали над чужим Отделом: открыт вопрос «Поместить Объект в Объект».
    fn ask_to_place(&mut self) -> bool {
        let [id] = self.drag.objects.as_slice() else {
            return false;
        };
        let place = self
            .drag
            .over
            .as_deref()
            .and_then(|over| self.object(over))
            .filter(|over| over.kind == NodeKind::Department);
        let (Some(object), Some(target)) = (self.object(id), place) else {
            return false;
        };
        if self.is_ancestor_of(&target.id, object) {
            return false;
        }
        let drop_cell = find_free_cell_in_dept_local(
            &self.canvas.objects,
            &target.id,
            object.rect.w,
            object.rect.h,
            id,
        )
        .unwrap_or((object.rect.x, object.rect.y));
        self.dialogs.place_object_confirm = Some(PlaceObjectConfirmData {
            object_id: id.clone(),
            object_name: object.name.clone(),
            object_kind: object.kind,
            target_id: target.id.clone(),
            target_name: target.name.clone(),
            target_kind: target.kind,
            drop_cell,
            start_cell: self.drag.start_cells.first().copied().unwrap_or_default(),
        });
        // До ответа узел стоит на прежнем месте.
        self.cancel_drag();
        true
    }

    /// Цепочка Отделов, в которых лежит узел: для журнала.
    fn parents_text(&self, id: &str) -> String {
        let parent = |id: &str| self.object(id).and_then(|object| object.parent.clone());
        let chain: Vec<String> = std::iter::successors(parent(id), |id| parent(id)).collect();
        if chain.is_empty() {
            String::new()
        } else {
            format!(" (родители: {})", chain.join(" → "))
        }
    }
}

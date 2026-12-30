//! Перенос Отделов и Процессов по карте.

use super::*;

impl PolygramApp {
    /// Начать перетаскивание одного объекта или группы выделенных объектов.
    /// Если кликнутый объект уже в выделении — тащит всю группу (как в Figma),
    /// иначе — только этот объект.
    pub(crate) fn start_drag_objects(&mut self, ids: Vec<String>, screen_pos: Pos2) {
        self.drag.objects = ids.clone();
        self.drag.offsets = Vec::new();
        self.drag.start_cells = Vec::new();
        for id in &ids {
            if let Some(obj) = self.canvas.objects.iter().find(|o| o.id == *id) {
                let screen_min = self.canvas.cell_to_screen(obj.rect.x, obj.rect.y);
                let click_cell_x = ((screen_pos.x / self.canvas.camera.zoom
                    - self.canvas.camera.offset.x)
                    / self.canvas.cell_size) as f32;
                let click_cell_y = ((screen_pos.y / self.canvas.camera.zoom
                    - self.canvas.camera.offset.y)
                    / self.canvas.cell_size) as f32;
                let top_left_cell_x =
                    (screen_min.x / self.canvas.camera.zoom - self.canvas.camera.offset.x)
                        / self.canvas.cell_size;
                let top_left_cell_y =
                    (screen_min.y / self.canvas.camera.zoom - self.canvas.camera.offset.y)
                        / self.canvas.cell_size;
                self.drag.offsets.push((
                    click_cell_x - top_left_cell_x,
                    click_cell_y - top_left_cell_y,
                ));
                self.drag.start_cells.push((obj.rect.x, obj.rect.y));
            }
        }
        self.drag.start_screen = Some(screen_pos);
        self.drag.over = None;
        self.drag.drop_target = None;
        self.drag.ghost = None;
        self.drag.object_dir = None;
        self.drag.visual_offset = None;
        self.drag.visual_ids = ids.iter().cloned().collect();

        let ids_str: Vec<String> = ids.iter().map(|id| {
            let kind = self.canvas.objects.iter()
                .find(|o| o.id == *id)
                .map(|o| format!("{:?}", o.kind))
                .unwrap_or_default();
            // Полная цепочка родителей: отдел → отдел → ...
            let mut chain: Vec<String> = Vec::new();
            let mut current_parent = self.canvas.objects.iter()
                .find(|o| o.id == *id)
                .and_then(|o| o.parent.as_ref());
            while let Some(pid) = current_parent {
                chain.push(pid.clone());
                current_parent = self.canvas.objects.iter()
                    .find(|o| o.id == *pid)
                    .and_then(|o| o.parent.as_ref());
            }
            let parent_info = if chain.is_empty() {
                String::new()
            } else {
                format!(" (родители: {})", chain.join(" → "))
            };
            format!("{id} {kind}{parent_info}")
        }).collect();
        self.log_event(
            LogCategory::Ui,
            "drag_start",
            None,
            format!("Начато перетаскивание объектов: {}", ids_str.join(", ")),
            None,
            None,
            true,
        );
    }

    /// Очистить состояние драга без сброса позиций объектов.
    /// Используется после успешного apply_batch, когда позиции уже применены.
    pub(crate) fn clear_drag_state(&mut self) {
        self.drag.objects = Vec::new();
        self.drag.offsets = Vec::new();
        self.drag.start_cells = Vec::new();
        self.drag.start_screen = None;
        self.drag.over = None;
        self.drag.drop_target = None;
        self.drag.ghost = None;
        self.drag.object_dir = None;
        self.drag.visual_offset = None;
        self.drag.visual_ids.clear();
        self.drag.visual_copy = None;
    }

    /// Сбросить состояние драга и вернуть объекты на исходные позиции
    /// (используется при отмене драга — открытии диалога или возврате на место).
    pub(crate) fn cancel_drag(&mut self) {
        // Вернуть объекты на исходные позиции, чтобы они не «залипли» на экране.
        for (i, id) in self.drag.objects.iter().enumerate() {
            let start_cell = self.drag.start_cells.get(i).copied().unwrap_or((0, 0));
            if let Some(o) = self.canvas.objects.iter_mut().find(|o| o.id == *id) {
                o.rect.x = start_cell.0;
                o.rect.y = start_cell.1;
            }
        }
        self.clear_drag_state();
    }

    /// Применить текущую позицию курсора ко всем перетаскиваемым объектам
    /// (привязка к клеткам). Отдел тащит своих детей, не входящих в группу.
    /// Также подсвечивает отдел под курсором.
    pub(crate) fn update_drag_objects(&mut self, ui: &mut egui::Ui, cursor: Pos2) {
        if self.drag.objects.is_empty() {
            return;
        }
        let cursor_world_x = (cursor.x / self.canvas.camera.zoom - self.canvas.camera.offset.x)
            / self.canvas.cell_size;
        let cursor_world_y = (cursor.y / self.canvas.camera.zoom - self.canvas.camera.offset.y)
            / self.canvas.cell_size;
        let drag_set: HashSet<&str> =
            self.drag.objects.iter().map(|s| s.as_str()).collect();
        // Определить наиболее вложенный отдел под курсором (исключая перетаскиваемые).
        // Rect родительского отдела охватывает всех потомков, поэтому ищем отдел
        // с наименьшей площадью rect, как в object_under (hit_test.rs).
        let mut under_dept: Option<(String, f32)> = None;
        if let Some(under_id) = self.canvas.objects.iter().find(|o| {
            let cx = (cursor.x / self.canvas.camera.zoom - self.canvas.camera.offset.x)
                / self.canvas.cell_size;
            let cy = (cursor.y / self.canvas.camera.zoom - self.canvas.camera.offset.y)
                / self.canvas.cell_size;
            let cursor_cell = (cx.round() as i32, cy.round() as i32);
            o.id != self.drag.objects.first().map(|s| s.as_str()).unwrap_or("")
                && !drag_set.contains(o.id.as_str())
                && cursor_cell.0 >= o.rect.x && cursor_cell.0 < o.rect.x + o.rect.w
                && cursor_cell.1 >= o.rect.y && cursor_cell.1 < o.rect.y + o.rect.h
        }).map(|o| o.id.clone()) {
            let cell_px = self.canvas.cell_px();
            // Собрать все отделы, содержащие курсор, и выбрать самый вложенный.
            for object in &self.canvas.objects {
                if object.kind != NodeKind::Department {
                    continue;
                }
                let r = &object.rect;
                let rect_px = egui::Rect::from_min_size(
                    self.canvas.cell_to_screen(r.x, r.y),
                    egui::Vec2::new(r.w as f32 * cell_px, r.h as f32 * cell_px),
                );
                if rect_px.contains(cursor) && !drag_set.contains(object.id.as_str()) {
                    let area = rect_px.area();
                    if under_dept.as_ref().map_or(true, |(_, a)| area < *a) {
                        under_dept = Some((object.id.clone(), area));
                    }
                }
            }
        }
        let mut over_dept: Option<String> = under_dept.as_ref().map(|(id, _)| id.clone());
        // Если под курсором процесс — взять его отдел (родителя).
        if over_dept.is_none() {
            if let Some(under_id) = self.canvas.objects.iter().find(|o| {
                let cx = (cursor.x / self.canvas.camera.zoom - self.canvas.camera.offset.x)
                    / self.canvas.cell_size;
                let cy = (cursor.y / self.canvas.camera.zoom - self.canvas.camera.offset.y)
                    / self.canvas.cell_size;
                let cursor_cell = (cx.round() as i32, cy.round() as i32);
                o.id != self.drag.objects.first().map(|s| s.as_str()).unwrap_or("")
                    && !drag_set.contains(o.id.as_str())
                    && cursor_cell.0 >= o.rect.x && cursor_cell.0 < o.rect.x + o.rect.w
                    && cursor_cell.1 >= o.rect.y && cursor_cell.1 < o.rect.y + o.rect.h
            }).map(|o| o.id.clone()) {
                if let Some(under_obj) = self.canvas.objects.iter().find(|o| o.id == under_id) {
                    match under_obj.kind {
                        NodeKind::Department => {
                            over_dept = Some(under_id);
                        }
                        NodeKind::Process => {
                            if let Some(dept_id) = &under_obj.parent {
                                if self.canvas.objects.iter().any(|o| o.id == *dept_id && o.kind == NodeKind::Department)
                                {
                                    over_dept = Some(dept_id.clone());
                                } else {
                                    over_dept = Some(under_id);
                                }
                            } else {
                                over_dept = Some(under_id);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        self.drag.over = over_dept.clone();

        // Переместить каждый объект группы, сохраняя относительные позиции.
        // rect остаётся привязанным к сетке (целые клетки) для логики и сброса;
        // визуальное плавное смещение задаётся drag_visual_offset (фракция клетки)
        // и применяется при отрисовке.
        let mut visual_offset: Option<(f32, f32)> = None;
        let mut visual_ids: HashSet<String> = self.drag.objects.iter().cloned().collect();
        for (i, id) in self.drag.objects.iter().enumerate() {
            let smooth_x = cursor_world_x - self.drag.offsets[i].0;
            let smooth_y = cursor_world_y - self.drag.offsets[i].1;
            let target_x = smooth_x.round() as i32;
            let target_y = smooth_y.round() as i32;
            if visual_offset.is_none() {
                visual_offset = Some((smooth_x - target_x as f32, smooth_y - target_y as f32));
            }
            if let Some(dragged) = self.canvas.objects.iter_mut().find(|o| o.id == *id) {
                let dx = target_x - dragged.rect.x;
                let dy = target_y - dragged.rect.y;
                dragged.rect.x = target_x;
                dragged.rect.y = target_y;
                // Отдел тащит всех своих прямых детей, кроме тех, что в группе перетаскивания.
                if dragged.kind == NodeKind::Department {
                    for child in self.canvas.objects.iter_mut().filter(|o| {
                        o.parent.as_deref() == Some(id) && !drag_set.contains(o.id.as_str())
                    }) {
                        child.rect.x += dx;
                        child.rect.y += dy;
                        visual_ids.insert(child.id.clone());
                    }
                }
            }
        }
        self.drag.visual_offset = visual_offset;
        self.drag.visual_ids = visual_ids;

        let painter = ui.painter();
        let cell_px = self.canvas.cell_px();
        // Подсветить отдел, над которым нависает группа.
        if let Some(dept_id) = &over_dept {
            if let Some(dept) = self.canvas.objects.iter().find(|o| o.id == *dept_id && o.kind == NodeKind::Department)
            {
                let r = &dept.rect;
                let rect_px = Rect::from_min_size(
                    self.canvas.cell_to_screen(r.x, r.y),
                    Vec2::new(r.w as f32 * cell_px, r.h as f32 * cell_px),
                );
                _ = rect_px;
            }
        }
    }

    /// Завершить перетаскивание группы объектов: применить MoveObject для каждого,
    /// чья позиция изменилась. Отдел перевозит детей, не входящих в группу.
    /// Для одного Процесса, брошенного в другой отдел — открыть диалог подтверждения
    /// переноса (сохранение старого поведения).
    ///
    /// Уведомление о наложении и жёлтая рамка отображаются только после сброса (Drop),
    /// никогда во время перетаскивания (Drag). Источник истины — жёлтая рамка:
    /// пересечение экранных прямоугольников объектов. Уведомление использует тот же
    /// триггер и ту же функцию, что и рамка. Исключений нет (уже внутри отдела,
    /// процесс в отделе как родитель и т.п. не проверяются).
    pub(crate) fn end_drag_objects(&mut self) {
        if self.drag.objects.is_empty() {
            self.drag.start_screen = None;
            return;
        }
        // Мышь отпустили: дальше место узла решает карта.
        self.drag.start_screen = None;
        let drag_set: HashSet<&str> =
            self.drag.objects.iter().map(|s| s.as_str()).collect();

        // Один объект над отделом — диалог репарентинга «Поместить Объект в Объект».
        // Это отдельный UX-поток; уведомление о наложении считается по тому же
        // триггеру, что и жёлтая рамка (пересечение экранных прямоугольников),
        // без исключений.
        if self.drag.objects.len() == 1 {
            let id = self.drag.objects[0].clone();
            if let Some(obj) = self.canvas.objects.iter().find(|o| o.id == id) {
                if matches!(obj.kind, NodeKind::Process | NodeKind::Department) {
                    if let Some(over_id) = &self.drag.over {
                        if let Some(over_obj) = self.canvas.objects.iter().find(|o| o.id == *over_id)
                        {
                            if matches!(over_obj.kind, NodeKind::Department) {
                                let start_cell =
                                    self.drag.start_cells.get(0).copied().unwrap_or((0, 0));
                                let object_size = (obj.rect.w, obj.rect.h);
                                let already_in_dept = self.is_ancestor_of(over_id.as_str(), obj);
                                let drop_cell = if already_in_dept {
                                    // Процесс уже находится в отделе: перемещаем на фактическую
                                    // позицию курсора (привязанную к сетке в update_drag_objects),
                                    // а не на первую свободную клетку отдела.
                                    (obj.rect.x, obj.rect.y)
                                } else {
                                    find_free_cell_in_dept_local(
                                        &self.canvas.objects,
                                        over_id,
                                        object_size.0,
                                        object_size.1,
                                        &id,
                                    )
                                    .unwrap_or((obj.rect.x, obj.rect.y))
                                };
                                let over_id_owned = over_id.clone();
                                // Триггер уведомления = триггер жёлтой рамки:
                                // пересечение экранных прямоугольников объектов на момент Drop.
                                let object_name = obj.name.clone();
                                let object_kind = obj.kind;
                                let target_name = over_obj.name.clone();
                                let target_kind = over_obj.kind;
                                if already_in_dept {
                                    // Процесс уже находится в отделе: перемещаем на фактическую
                                    // позицию курсора (привязанную к сетке в update_drag_objects),
                                    // а не на первую свободную клетку отдела.
                                    // Репарентинг не требуется — он уже дочерний элемент.
                                    if drop_cell != start_cell {
                                        self.apply_batch(vec![Command::MoveObject {
                                            object: id.clone(),
                                            at: [drop_cell.0, drop_cell.1],
                                        }]);
                                    } else if let Some(o) = self
                                        .canvas
                                        .objects
                                        .iter_mut()
                                        .find(|o| o.id == id)
                                    {
                                        o.rect.x = start_cell.0;
                                        o.rect.y = start_cell.1;
                                    }
                                    self.clear_drag_state();
                                    return;
                                }
                                // Не в отделе: откроем диалог репарентинга.
                                // cancel_drag сбросит координаты на стартовые (на случай отмены диалога),
                                // а уведомление установим после него.
                                self.dialogs.place_object_confirm =
                                    Some(PlaceObjectConfirmData {
                                        object_id: id.clone(),
                                        object_name,
                                        object_kind,
                                        target_id: over_id_owned.clone(),
                                        target_name,
                                        target_kind,
                                        drop_cell,
                                        start_cell,
                                    });
                                self.cancel_drag();
                                return;
                            }
                        }
                    }
                }
            }
        }

        // Свободное место: переместить все объекты группы, сохраняя относительные позиции.
        let mut cmds: Vec<Command> = Vec::new();
        let mut any_moved = false;
        for (i, id) in self.drag.objects.iter().enumerate() {
            let start_cell = self.drag.start_cells.get(i).copied().unwrap_or((0, 0));
            let Some(obj) = self.canvas.objects.iter().find(|o| o.id == *id).cloned() else {
                continue;
            };
            if (obj.rect.x, obj.rect.y) == start_cell {
                continue;
            }
            any_moved = true;
            cmds.push(Command::MoveObject {
                object: id.clone(),
                at: [obj.rect.x, obj.rect.y],
            });
            // Отдел перевозит детей, не входящих в группу.
            if obj.kind == NodeKind::Department {
                for child in self.canvas.objects.iter().filter(|o| {
                    o.parent.as_deref() == Some(id) && !drag_set.contains(o.id.as_str())
                }) {
                    cmds.push(Command::MoveObject {
                        object: child.id.clone(),
                        at: [child.rect.x, child.rect.y],
                    });
                }
            }
        }
        if !any_moved {
            // Вернуть на исходные позиции (отмена).
            for (i, id) in self.drag.objects.iter().enumerate() {
                let start_cell = self.drag.start_cells.get(i).copied().unwrap_or((0, 0));
                if let Some(o) = self.canvas.objects.iter_mut().find(|o| o.id == *id) {
                    o.rect.x = start_cell.0;
                    o.rect.y = start_cell.1;
                }
            }
            let ids_str: Vec<String> = self.drag.objects.iter().map(|id| {
                let mut chain: Vec<String> = Vec::new();
                let mut current_parent = self.canvas.objects.iter()
                    .find(|o| o.id == *id)
                    .and_then(|o| o.parent.as_ref());
                while let Some(pid) = current_parent {
                    chain.push(pid.clone());
                    current_parent = self.canvas.objects.iter()
                        .find(|o| o.id == *pid)
                        .and_then(|o| o.parent.as_ref());
                }
                let parent_info = if chain.is_empty() {
                    String::new()
                } else {
                    format!(" (родители: {})", chain.join(" → "))
                };
                format!("{id}{parent_info}")
            }).collect();
            self.log_event(
                LogCategory::Ui,
                "drag_cancel",
                None,
                format!("Перетаскивание отменено для объектов: {}", ids_str.join(", ")),
                None,
                None,
                true,
            );
        } else {
            self.apply_batch(cmds);
            let ids_str: Vec<String> = self.drag.objects.iter().map(|id| {
                let mut chain: Vec<String> = Vec::new();
                let mut current_parent = self.canvas.objects.iter()
                    .find(|o| o.id == *id)
                    .and_then(|o| o.parent.as_ref());
                while let Some(pid) = current_parent {
                    chain.push(pid.clone());
                    current_parent = self.canvas.objects.iter()
                        .find(|o| o.id == *pid)
                        .and_then(|o| o.parent.as_ref());
                }
                let parent_info = if chain.is_empty() {
                    String::new()
                } else {
                    format!(" (родители: {})", chain.join(" → "))
                };
                format!("{id}{parent_info}")
            }).collect();
            self.log_event(
                LogCategory::State,
                "move_object",
                None,
                format!("Объекты перемещены: {}", ids_str.join(", ")),
                None,
                None,
                true,
            );
        }

        self.clear_drag_state();
    }
}

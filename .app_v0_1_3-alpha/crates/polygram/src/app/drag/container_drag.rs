//! Перетаскивание контейнера и показателя как объекта.
//! Отвечает за:
//! - start_drag_container — начало драга контейнера (шапка контейнера в карточке процесса);
//! - start_drag_metric_object — начало драга показателя как объекта;
//! - object_drag_preview — отделы под курсором и призрачная копия;
//! - end_drag_container_or_metric — завершение драга контейнера/показателя через доменную логику.

use egui::{Pos2};
use polygram_canvas::paint::constants::{
    CONTAINER_HEADER_H_PX, CONTAINER_PADDING_PX, GAP_PX, ROW_H_PX,
};
use polygram_core::{
    Command,
    drag_domain::{compute_object_drop_commands_with_target, ObjectDropContext},
    geometry::Geometry,
    types::{ContainerDirection, Direction, NodeKind},
};
use crate::app::{DragVisualCopy, PolygramApp};
use crate::app::log::LogCategory;

impl PolygramApp {
    /// Начать перетаскивание контейнера как объекта (единичная операция).
    pub(crate) fn start_drag_container(&mut self, id: String, dir: ContainerDirection, screen_pos: Pos2) {
        self.start_drag_objects(vec![id.clone()], screen_pos);
        self.drag_object_dir = Some(dir);
        self.drag_over = None;
        self.drag_ghost = None;
        // Визуальная копия контейнера со всеми показателями под курсором.
        // Если показателей нет — копию не создаём.
        if let Some(obj) = self.canvas.objects.iter().find(|o| o.id == id).cloned() {
            let zoom = self.canvas.camera.zoom;
            let entries = match dir {
                ContainerDirection::Request => obj.requests.clone(),
                ContainerDirection::Result => obj.results.clone(),
                _ => Vec::new(),
            };
            if entries.is_empty() {
                return;
            }
            let dir = match dir {
                ContainerDirection::Request => Direction::Request,
                ContainerDirection::Result => Direction::Result,
                _ => Direction::Request,
            };
            let width = (512.0 - 2.0 * CONTAINER_PADDING_PX) * zoom;
            let height = Self::container_total_height(entries.len(), zoom);
            self.drag_visual_copy = Some(DragVisualCopy::ContainerCopy {
                obj_id: id.clone(),
                dir,
                entries,
                width,
                height,
                pos: screen_pos,
            });
        }

        self.log_state.log(
            LogCategory::Ui,
            "drag_container_start",
            Some(&id),
            format!("Начато перетаскивание контейнера объекта {}", id),
            None,
            None,
            true,
        );
    }

    /// Начать перетаскивание показателя как объекта (единичная операция).
    pub(crate) fn start_drag_metric_object(&mut self, id: String, dir: ContainerDirection, screen_pos: Pos2) {
        self.start_drag_objects(vec![id.clone()], screen_pos);
        self.drag_object_dir = Some(dir);
        self.drag_over = None;
        self.drag_ghost = None;
        // Визуальная копия контейнера со всеми показателями под курсором.
        // Если показателей нет — копию не создаём.
        if let Some(obj) = self.canvas.objects.iter().find(|o| o.id == id).cloned() {
            let zoom = self.canvas.camera.zoom;
            let entries = match dir {
                ContainerDirection::Request => obj.requests.clone(),
                ContainerDirection::Result => obj.results.clone(),
                _ => Vec::new(),
            };
            if entries.is_empty() {
                return;
            }
            let dir = match dir {
                ContainerDirection::Request => Direction::Request,
                ContainerDirection::Result => Direction::Result,
                _ => Direction::Request,
            };
            let width = (512.0 - 2.0 * CONTAINER_PADDING_PX) * zoom;
            let height = Self::container_total_height(entries.len(), zoom);
            self.drag_visual_copy = Some(DragVisualCopy::ContainerCopy {
                obj_id: id,
                dir,
                entries,
                width,
                height,
                pos: screen_pos,
            });
        }
    }

    /// Вычислить высоту контейнера при заданном количестве показателей.
    fn container_total_height(n_entries: usize, zoom: f32) -> f32 {
        let container_header_h = CONTAINER_HEADER_H_PX * zoom;
        let row_h = ROW_H_PX * zoom;
        let gap = GAP_PX * zoom;
        let container_padding = CONTAINER_PADDING_PX * zoom;
        if n_entries == 0 {
            container_padding + container_header_h + row_h + container_padding
        } else {
            container_padding + container_header_h + n_entries as f32 * row_h + (n_entries - 1) as f32 * gap + container_padding
        }
    }

    /// Вычислить отдел под курсором для перетаскиваемого объекта (контейнер/показатель).
    pub(crate) fn object_drag_preview(
        &self,
        cursor: Pos2,
    ) -> (Option<String>, Option<(i32, i32)>, Option<String>) {
        let Some(drag_id) = self.drag_objects.first().map(|s| s.as_str()) else {
            return (None, None, None);
        };
        let zoom = self.canvas.camera.zoom;
        let offset = self.canvas.camera.offset;
        let cell_size = self.canvas.cell_size;
        let cursor_world_x = (cursor.x / zoom - offset.x) / cell_size;
        let cursor_world_y = (cursor.y / zoom - offset.y) / cell_size;
        let cursor_cell = (cursor_world_x.round() as i32, cursor_world_y.round() as i32);

        // Найти наиболее вложенный отдел под курсором (исключая перетаскиваемый),
        // так как rect родительского отдела охватывает всех потомков. Выбираем отдел
        // с наименьшей площадью rect, как в object_under (hit_test.rs).
        let cell_px = self.canvas.cell_px();
        let mut under_dept: Option<(String, f32)> = None;
        for object in &self.canvas.objects {
            if object.id == drag_id || object.kind != NodeKind::Department {
                continue;
            }
            let r = &object.rect;
            let rect_px = egui::Rect::from_min_size(
                self.canvas.cell_to_screen(r.x, r.y),
                egui::Vec2::new(r.w as f32 * cell_px, r.h as f32 * cell_px),
            );
            if rect_px.contains(cursor) {
                let area = rect_px.area();
                if under_dept.as_ref().map_or(true, |(_, a)| area < *a) {
                    under_dept = Some((object.id.clone(), area));
                }
            }
        }

        // Найти процесс под курсором (исключая перетаскиваемый).
        let target_process = self
            .process_under(cursor, &self.engine.dynamic_state())
            .filter(|id| id != drag_id);

        let mut over = match under_dept.as_ref() {
            Some((dept_id, _)) => Some(dept_id.clone()),
            None => match target_process.as_deref().and_then(|id| {
                self.canvas.objects.iter().find(|o| o.id == id)
            }) {
                Some(under_obj) if under_obj.kind == NodeKind::Process => under_obj
                    .parent
                    .as_ref()
                    .filter(|dept_id| {
                        self.canvas.objects.iter().any(|o| {
                            o.id == **dept_id && o.kind == NodeKind::Department
                        })
                    })
                    .cloned(),
                _ => None,
            },
        };
        if let Some(process) = target_process.as_deref().filter(|id| {
            self.canvas.objects.iter().any(|o| o.id == *id && o.kind == NodeKind::Process)
        }) {
            if over.is_none() {
                over = Some(process.to_owned());
            }
        }

        let ghost = Some(cursor_cell);

        (over, ghost, target_process.map(|id| id))
    }

    /// Завершить перетаскивание контейнера или показателя как объекта.
    /// Вычисляет команды через доменную логику и применяет их.
    pub(crate) fn end_drag_container_or_metric(&mut self) {
        let Some(drag_id) = self.drag_objects.first().cloned() else {
            self.clear_drag_state();
            return;
        };
        let start_cell = self.drag_start_cells.get(0).copied().unwrap_or((0, 0));
        let Some(obj) = self.canvas.objects.iter().find(|o| o.id == drag_id).cloned() else {
            self.clear_drag_state();
            return;
        };

        // Конечная клетка.
        let drop_cell = self.drag_ghost.unwrap_or((obj.rect.x, obj.rect.y));

        // Если позиция не изменилась — отмена.
        if drop_cell == start_cell {
            self.log_state.log(
                LogCategory::Ui,
                "drag_container_cancel",
                Some(&drag_id),
                format!("Перетаскивание контейнера отменено для объекта {}", drag_id),
                None,
                None,
                true,
            );
            self.clear_drag_state();
            return;
        }

        let geometry = Geometry {
            rev: 0,
            objects: self.canvas.objects.clone(),
            edges: self.canvas.edges.clone(),
        };
        let ctx = ObjectDropContext {
            geometry,
            dragged_id: drag_id.clone(),
            start_cell,
            drop_cell,
            over_dept: self.drag_over.clone(),
            dragged_size: (obj.rect.w, obj.rect.h),
            dragged_dir: self.drag_object_dir,
        };
        let result = compute_object_drop_commands_with_target(
            &ctx,
            self.drag_drop_target.as_deref(),
        );

        if !result.commands.is_empty() {
            // Подсчитаем типы команд до перемещения.
            let mut created_processes = 0;
            let mut added_entries = 0;
            let mut connections = 0;
            for cmd in &result.commands {
                match cmd {
                    Command::AddObject { kind: NodeKind::Process, .. } => created_processes += 1,
                    Command::AddMetricEntry { .. } => added_entries += 1,
                    Command::Connect { .. } => connections += 1,
                    _ => {}
                }
            }

            self.apply_batch(result.commands);

            // Логируем что произошло при дропе контейнера/показателя как объекта.
            let dir_label = match self.drag_object_dir {
                Some(ContainerDirection::Request) => "Запрос",
                Some(ContainerDirection::Result) => "Результат",
                _ => "неизвестно",
            };
            let mut details = format!(
                "Дроп контейнера {} ({}) в клетку ({},{})",
                drag_id, dir_label, drop_cell.0, drop_cell.1
            );
            if created_processes > 0 {
                details.push_str(&format!(", создано процессов: {}", created_processes));
            }
            if added_entries > 0 {
                details.push_str(&format!(", добавлено показателей: {}", added_entries));
            }
            if connections > 0 {
                details.push_str(&format!(", соединено связей: {}", connections));
            }

            self.log_state.log(
                LogCategory::State,
                "drag_container_end",
                Some(&drag_id),
                details,
                None,
                None,
                true,
            );
        }

        // Для перетаскивания контейнера/показателя как объекта НЕ перемещаем
        // исходный объект (доменная логика создаёт новый Процесс и копирует показатели).
        // Перемещаем только при обычном драге объекта без dragged_dir.
        if self.drag_object_dir.is_none() {
            if let Some(o) = self.canvas.objects.iter_mut().find(|o| o.id == drag_id) {
                o.rect.x = result.final_cell.0;
                o.rect.y = result.final_cell.1;
            }
        }

        self.clear_drag_state();
    }
}

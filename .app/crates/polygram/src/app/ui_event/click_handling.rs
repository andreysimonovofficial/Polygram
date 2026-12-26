//! Обработка кликов на холсте: выделение, добавление показателя, контекстное меню, переименование.

use egui::{PointerButton};
use polygram_core::types::Direction;
use polygram_core::runtime::Published;
use crate::app::PolygramApp;
use crate::app::interaction::linked_processes;
use crate::app::log::LogCategory;

impl PolygramApp {
    /// Обработать клики по холсту: ПКМ контекстное меню, ЛКМ выделение,
    /// клик на "+ Добавить показатель", двойной клик переименование.
    pub(crate) fn handle_canvas_clicks(
        &mut self,
        ui: &egui::Ui,
        published: &Published,
    ) {
        // ПКМ: контекстное меню на отделе/процессе или пустом месте
        if ui.input(|i| i.pointer.secondary_clicked()) {
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                self.selection_box_start = None;
                self.right_click = Some(pos);
                self.right_click_metric = self
                    .canvas
                    .drag_metric_hotspots
                    .iter()
                    .rev()
                    .find(|(_, _, name, rect)| !name.is_empty() && rect.contains(pos))
                    .map(|(object_id, direction, entry_id, _)| {
                        crate::app::dialogs::MetricTarget {
                            object_id: object_id.clone(),
                            direction: *direction,
                            entry_id: entry_id.clone(),
                        }
                    });
                self.right_click_object = self.process_under(pos, &published.dynamic)
                    .or_else(|| self.object_under(pos));
                if self.right_click_metric.is_none() {
                    if let Some(object_id) = &self.right_click_object {
                        if !self.selected_objects.contains(object_id) {
                            self.selected_objects.clear();
                            self.selected_objects.push(object_id.clone());
                            self.highlighted_metric = None;
                            self.selected_container = None;
                        }
                    }
                }
                self.context_submenu = crate::app::interaction::ContextSubmenu::None;
                self.menu_just_opened = true;
            }
        }

        // ЛКМ клик: выделение объекта
        if ui.input(|i| i.pointer.primary_clicked()) {
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                let ctrl = ui.ctx().input(|i| i.modifiers.ctrl);

                // Проверяем клик по заголовку объекта (выделение).
                if let Some(id) = self.header_under(pos) {
                    self.selection_box_start = None;
                    self.toggle_select(id.clone(), ctrl);
                    self.highlighted_metric = None;
                    self.selected_container = None;
                    self.log_event(
                        LogCategory::Ui,
                        "click",
                        Some(&id),
                        format!("Выделен объект {}", id),
                        None,
                        None,
                        true,
                    );
                } else if let Some((obj_id, container_dir)) = self.container_header_under(pos) {
                    let direction = container_dir.into_direction();
                    self.selection_box_start = None;
                    self.selected_objects = vec![obj_id.clone()];
                    self.selected_container = Some((obj_id.clone(), direction));
                    self.highlighted_metric = None;
                    self.log_event(
                        LogCategory::Ui,
                        "click",
                        Some(&obj_id),
                        format!("Выделен контейнер ({:?})", direction),
                        None,
                        None,
                        true,
                    );
                } else {
                    let add_metric_hit: Option<(String, Direction)> = self.canvas.add_metric_hotspots.iter()
                        .find(|(_, _, rect)| rect.contains(pos))
                        .map(|(id, dir, _)| (id.clone(), *dir));

                    if let Some((obj_id, dir)) = add_metric_hit {
                        // Клик на "+ Добавить показатель" — открыть диалог добавления показателя.
                        let n = match dir {
                            Direction::Request => self.canvas.objects.iter()
                                .find(|o| o.id == obj_id)
                                .map(|o| o.requests.len())
                                .unwrap_or(0),
                            Direction::Result => self.canvas.objects.iter()
                                .find(|o| o.id == obj_id)
                                .map(|o| o.results.len())
                                .unwrap_or(0),
                        };
                        self.dialogs.add_metric_defaults(obj_id.clone(), dir, n);
                        self.dialogs.add_metric_process_name = self.canvas.objects.iter()
                            .find(|o| o.id == obj_id)
                            .map(|o| o.name.clone())
                            .unwrap_or_default();
                        self.cancel_drag();
                        self.log_event(
                            LogCategory::Ui,
                            "click",
                            Some(&obj_id),
                            format!("Клик на «+ Добавить показатель» ({:?})", dir),
                            None,
                            None,
                            true,
                        );
                    } else {
                        // Проверяем клик по строке показателя (подсветка).
                        let metric_hotspot: Option<(String, Direction, String, egui::Rect)> =
                            self.canvas.drag_metric_hotspots.iter()
                                .find(|(_, _, _, rect)| rect.contains(pos))
                                .map(|(id, dir, name, rect)| (id.clone(), *dir, name.clone(), *rect));

                        if let Some((obj_id, dir, name, rect)) = metric_hotspot {
                            // Клик выделяет показатель и показывает связанные с ним процессы.
                            self.selection_box_start = None;
                            self.selected_objects = vec![obj_id.clone()];
                            self.selected_container = None;
                            self.highlighted_metric = Some((obj_id.clone(), dir, name.clone()));
                            linked_processes::open(self, published, &obj_id, dir, &name, rect);
                            self.log_event(
                                LogCategory::Ui,
                                "click",
                                Some(&obj_id),
                                format!("Клик по показателю «{}» ({:?})", name, dir),
                                None,
                                None,
                                true,
                            );
                        } else {
                            // Клик не по строке показателя — сбрасываем подсветку.
                            self.highlighted_metric = None;
                            // Проверяем клик по процессу.
                            let mut clicked_process = false;
                            if let Some(obj_id) = self.process_under(pos, &published.dynamic) {
                                self.selection_box_start = None;
                                self.toggle_select(obj_id.clone(), ctrl);
                                self.selected_container = None;
                                clicked_process = true;
                                self.log_event(
                                    LogCategory::Ui,
                                    "click",
                                    Some(&obj_id),
                                    format!("Выделен объект {}", obj_id),
                                    None,
                                    None,
                                    true,
                                );
                            }
                            if !clicked_process {
                                // Клик по пустому месту — сбрасываем выделение.
                                self.selected_objects.clear();
                                self.selected_container = None;
                                self.log_event(
                                    LogCategory::Ui,
                                    "click",
                                    None,
                                    "Клик по пустому месту — выделение сброшено".to_owned(),
                                    None,
                                    None,
                                    true,
                                );
                            }
                        }
                    }
                }
            }
        }

        // Двойной клик по процессу — инлайн-переименование
        if ui.input(|i| i.pointer.button_double_clicked(PointerButton::Primary)) {
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                if let Some(obj_id) = self.process_under(pos, &published.dynamic) {
                    let obj_name = self
                        .canvas
                        .objects
                        .iter()
                        .find(|o| o.id == obj_id)
                        .map(|o| o.name.clone())
                        .unwrap_or_default();
                    self.dialogs.edit_target = Some(obj_id.clone());
                    self.dialogs.edit_input = obj_name.clone();
                    self.selected_objects.clear();
                    self.selected_container = None;
                    self.highlighted_metric = None;
                    self.linked_processes = None;
                    self.cancel_drag();
                    self.drag_metric_source = None;
                    self.selection_box_start = None;
                    self.log_event(
                        LogCategory::Ui,
                        "double_click",
                        Some(&obj_id),
                        format!("Двойной клик по объекту «{}» — переименование", obj_name),
                        None,
                        None,
                        true,
                    );
                }
            }
        }
    }
}

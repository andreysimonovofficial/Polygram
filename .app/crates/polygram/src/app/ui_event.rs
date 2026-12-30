//! Обработка событий взаимодействия на холсте (CentralPanel).
//! Отвечает за:
//! - интеракцию с холстом (клик, драг, панорамирование, selection box);
//! - начало/конец перетаскивания объектов;
//! - драг-показателя и реордер/соединение показателей;
//! - выделение рамкой.
//! Диалоги после панели обрабатываются в mod.rs (ui()).
//!
//! Декомпозирован по модулям:
//! - `click_handling` — клики: выделение, добавление показателя, контекстное меню, переименование
//! - `metric_drag`    — перетаскивание показателя: соединение, реордер
//! - `selection_box`  — выделение рамкой

use crate::app::log::LogCategory;
use crate::app::{DragVisualCopy, PolygramApp};
use egui::PointerButton;
use polygram_core::{runtime::Published, Command};

pub(crate) mod click_handling;
pub(crate) mod metric_drag;
pub(crate) mod selection_box;

/// Камера прошлого кадра: по ней виден конец движения.
#[derive(Default)]
pub struct CameraSeen {
    pub(crate) zoom: f32,
    pub(crate) offset: egui::Vec2,
    pub(crate) moving: bool,
}

impl PolygramApp {
    /// Обработать весь блок CentralPanel: интеракцию с холстом,
    /// перетаскивание объектов, панорамирование камеры, выделение рамкой.
    /// Вызывается из `ui()` внутри `egui::CentralPanel::show()`.
    pub(crate) fn handle_canvas_panel(&mut self, ui: &mut egui::Ui, published: &Published) {
        let canvas_response = ui.interact(
            ui.clip_rect(),
            ui.scope_id().with("canvas"),
            egui::Sense::click_and_drag(),
        );

        self.update_camera_navigation(ui.ctx(), &canvas_response, ui.clip_rect());
        self.canvas.handle_camera(ui.ctx(), &canvas_response, ui);

        self.log_camera();
        self.refresh_geometry();
        self.paint_canvas(ui, published);
        self.apply_overlap_confirms();
        // Кнопки навигации располагаются поверх холста. Пока указатель над ними,
        // новые клики и драги холста не обрабатываются; уже начатый драг продолжается.
        let navigation_hovered = self.render_navigation_buttons(ui, &published.dynamic);
        if navigation_hovered
            && self.drag.objects.is_empty()
            && self.drag.metric_source.is_none()
            && self.selection_box_start.is_none()
        {
            return;
        }

        if !canvas_response.hovered() {
            // Границы экрана в клетках для уведомления о наложении.
            let clip = ui.clip_rect();
            let camera = &self.canvas.camera;
            let cell_size = self.canvas.cell_size;
            let world_left = camera.offset.x + clip.left() / camera.zoom;
            let world_right = camera.offset.x + clip.right() / camera.zoom;
            let world_top = camera.offset.y + clip.top() / camera.zoom;
            let world_bottom = camera.offset.y + clip.bottom() / camera.zoom;
            let screen_bounds = super::interaction::overlap_notification::ScreenCellBounds {
                min_x: (world_left / cell_size).floor() as i32,
                max_x: (world_right / cell_size).ceil() as i32,
                min_y: (world_top / cell_size).floor() as i32,
                max_y: (world_bottom / cell_size).ceil() as i32,
            };
            super::interaction::context_menu(
                self,
                ui.ctx(),
                published,
                self.canvas.theme,
                &screen_bounds,
            );
            super::interaction::rename_dialog(self, ui.ctx());
            return;
        }

        // Обработка кликов (вынесено в click_handling)
        self.handle_canvas_clicks(ui, published);

        self.begin_canvas_drag(ui, &canvas_response);
        self.continue_canvas_drag(ui, published, &canvas_response);
        self.finish_canvas_drag(ui, published);
    }

    /// Журнал пишет начало и конец движения камеры, а не каждый кадр.
    fn log_camera(&mut self) {
        // Логирование изменений камеры (зум/панорамирование) — только начало и конец движения.
        let zoom_changed = (self.canvas.camera.zoom - self.camera_seen.zoom).abs() > 0.001;
        let pan_changed = (self.canvas.camera.offset - self.camera_seen.offset).length() > 0.001;

        if zoom_changed || pan_changed {
            if !self.camera_seen.moving {
                // Камера только начала двигаться — логируем начальное положение.
                self.log_state.log(
                    LogCategory::Ui,
                    "camera_start",
                    None,
                    format!(
                        "Камера: начало движения, зум {:.2}, смещение ({:.0},{:.0})",
                        self.canvas.camera.zoom,
                        self.canvas.camera.offset.x,
                        self.canvas.camera.offset.y
                    ),
                    None,
                    None,
                    true,
                );
                self.camera_seen.moving = true;
            }
            self.camera_seen.zoom = self.canvas.camera.zoom;
            self.camera_seen.offset = self.canvas.camera.offset;
        } else if self.camera_seen.moving {
            // Камера остановилась — логируем конечное положение.
            self.log_state.log(
                LogCategory::Ui,
                "camera_end",
                None,
                format!(
                    "Камера: конец движения, зум {:.2}, смещение ({:.0},{:.0})",
                    self.canvas.camera.zoom,
                    self.canvas.camera.offset.x,
                    self.canvas.camera.offset.y
                ),
                None,
                None,
                true,
            );
            self.camera_seen.moving = false;
        }
    }

    /// Места узлов этого кадра с учётом того, что сейчас тянут.
    fn refresh_geometry(&mut self) {
        // Геометрия с учётом перетаскивания, кэшируется в простое.
        let geometry = if self.drag.objects.is_empty() {
            if let Some(ref cached) = self.cached_geometry {
                cached.clone()
            } else {
                let geometry = crate::app::departments::geometry_with_predictions(
                    &self.canvas.objects,
                    None,
                    None,
                );
                self.cached_geometry = Some(geometry.clone());
                geometry
            }
        } else {
            crate::app::departments::geometry_with_predictions(
                &self.canvas.objects,
                self.drag.objects.first().map(|s| s.as_str()),
                self.drag.over.as_deref(),
            )
        };
        self.canvas.objects = geometry.objects;
    }

    /// Рисует карту вместе с тем, что несёт указатель.
    fn paint_canvas(&mut self, ui: &mut egui::Ui, published: &Published) {
        // Плавное визуальное смещение перетаскиваемых объектов (пиксели экрана).
        // rect остаётся привязанным к сетке; визуально объект сдвигается на
        // фракцию клетки, чтобы двигаться плавно, а не прыгать по клеткам.
        let cell_px = self.canvas.cell_px();
        let drag_shift = self
            .drag
            .visual_offset
            .map(|(ox, oy)| egui::Vec2::new(ox * cell_px, oy * cell_px));
        let drag_ids = &self.drag.visual_ids;
        // Синхронизируем выделение показателя и контейнера с холстом для отрисовки.
        self.canvas.highlighted_metric = self.highlighted_metric.clone();
        self.canvas.selected_container = self.selected_container.clone();
        // Уведомления о наложении: (id объекта, target_x, target_y) для отрисовки
        // как визуального состояния карточки.
        let overlap_notifications: Vec<(String, i32, i32)> = self
            .overlap_notifications
            .iter()
            .filter_map(|n| n.target_cell.map(|(tx, ty)| (n.object_id.clone(), tx, ty)))
            .collect();

        let drag_visual_object = self.drag.visual_copy.as_ref().and_then(|c| match c {
            DragVisualCopy::Object(obj, pos) => Some((obj, *pos)),
            DragVisualCopy::MetricRow { .. } | DragVisualCopy::ContainerCopy { .. } => None,
        });
        let drag_visual_metric = self.drag.visual_copy.as_ref().and_then(|c| match c {
            DragVisualCopy::MetricRow {
                obj_id,
                dir,
                name,
                row_w,
                pos,
            } => Some((obj_id.as_str(), *dir, name.as_str(), *row_w, *pos)),
            _ => None,
        });
        let drag_visual_container = self.drag.visual_copy.as_ref().and_then(|c| match c {
            DragVisualCopy::ContainerCopy {
                obj_id,
                dir,
                entries,
                width,
                height,
                pos,
            } => Some((
                obj_id.as_str(),
                *dir,
                entries.clone(),
                *width,
                *height,
                *pos,
            )),
            _ => None,
        });

        self.canvas.paint(
            ui,
            &published.dynamic,
            self.menu.object.as_deref(),
            &self.selected_objects,
            drag_shift.map(|shift| (shift, drag_ids)),
            !self.drag.objects.is_empty(),
            &overlap_notifications,
            drag_visual_object,
            drag_visual_metric,
            drag_visual_container,
        );
    }

    /// «Да» в уведомлениях о наложении.
    fn apply_overlap_confirms(&mut self) {
        // Применить подтверждения кнопки «Да» из уведомлений о наложении.
        if !self.canvas.overlap_confirms.is_empty() {
            let confirms: Vec<(String, [i32; 2])> = self
                .canvas
                .overlap_confirms
                .iter()
                .map(|(id, at)| (id.clone(), *at))
                .collect();
            let mut cmds: Vec<Command> = Vec::new();
            for (object_id, at) in &confirms {
                cmds.push(Command::MoveObject {
                    object: object_id.clone(),
                    at: *at,
                });
                let parent_info = self
                    .canvas
                    .objects
                    .iter()
                    .find(|o| o.id == *object_id)
                    .and_then(|o| o.parent.as_ref())
                    .map(|p| format!(" (родитель: {})", p))
                    .unwrap_or_default();
                self.log_event(
                    LogCategory::Ui,
                    "overlap_move",
                    Some(object_id),
                    format!(
                        "Перемещение через уведомление о наложении (кнопка «Переместить») объекта {} в клетку ({},{}){}",
                        object_id, at[0], at[1], parent_info
                    ),
                    None,
                    None,
                    true,
                );
            }
            self.apply_batch(cmds);
            self.overlap_notifications.retain(|n| {
                !self
                    .canvas
                    .overlap_confirms
                    .iter()
                    .any(|c| c.0 == n.object_id)
            });
        }
    }

    /// Нажали и повели: узел, контейнер, показатель или рамка.
    fn begin_canvas_drag(&mut self, ui: &egui::Ui, canvas_response: &egui::Response) {
        // ---- Начало взаимодействия: драг отдела/процесса за шапку, драг контейнера, драг показателя или selection box ----
        if canvas_response.drag_started_by(PointerButton::Primary)
            && self.drag.objects.is_empty()
            && self.drag.metric_source.is_none()
            && self.dialogs.metric.is_none()
        {
            // Быстрая мышь к началу перетаскивания уже ушла со строки: важно, где её нажали.
            let pressed = ui.input(|input| input.pointer.press_origin());
            if let Some(pos) = pressed.or(canvas_response.interact_pointer_pos()) {
                // Не начинаем драг, если клик на кнопке "+ Добавить показатель":
                let on_add_metric = self
                    .canvas
                    .add_metric_hotspots
                    .iter()
                    .any(|(_, _, rect)| rect.contains(pos));
                if on_add_metric {
                    // Пусть клик-обработчик ниже откроет диалог добавления показателя.
                } else if let Some((id, dir)) = self.container_header_under(pos) {
                    // Шапка контейнера (включая шапку внутри карточка процесса) — драг контейнера.
                    self.start_drag_container(id, dir, pos);
                } else if let Some(id) = self.header_under(pos) {
                    // Заголовок отдела или процесса — драг только из шапки.
                    // Если объект уже выделен — тащит всю группу (как в Figma), иначе только его.
                    let ctrl = ui.ctx().input(|i| i.modifiers.ctrl);
                    let already_selected = self.selected_objects.contains(&id);
                    if !ctrl && !already_selected {
                        self.selected_objects = vec![id.clone()];
                    }
                    self.start_drag_objects(self.selected_objects.clone(), pos);
                } else if let Some((obj_id, dir, name)) = self.drag_metric_under(pos) {
                    // Начало перетаскивания показателя (соединение/переордер записей).
                    self.start_drag_metric(obj_id, dir, name, pos);
                } else {
                    self.selection_box_start = Some(pos);
                    self.log_event(
                        LogCategory::Ui,
                        "selection_box",
                        None,
                        "Выделение рамкой: начато".to_owned(),
                        None,
                        None,
                        true,
                    );
                }
            }
        }
    }

    /// Указатель ведут с нажатой кнопкой.
    fn continue_canvas_drag(
        &mut self,
        ui: &mut egui::Ui,
        published: &Published,
        canvas_response: &egui::Response,
    ) {
        // ---- Отрисовка selection box и обновление позиции драга при перетаскивании ----
        if canvas_response.dragged_by(PointerButton::Primary)
            || canvas_response.drag_stopped_by(PointerButton::Primary)
        {
            if let Some(cur) = canvas_response.interact_pointer_pos() {
                // Обновить позицию визуальной копии под курсором.
                if let Some(copy) = &mut self.drag.visual_copy {
                    match copy {
                        DragVisualCopy::Object(_, copy_pos) => *copy_pos = cur,
                        DragVisualCopy::MetricRow { pos: copy_pos, .. } => *copy_pos = cur,
                        DragVisualCopy::ContainerCopy { pos: copy_pos, .. } => *copy_pos = cur,
                    }
                }

                if !self.drag.objects.is_empty() {
                    if self.drag.object_dir.is_some() {
                        // Драг контейнера/показателя как объекта (включая шапку контейнера внутри карточка процесса).
                        // Исходный объект НЕ перемещается — доменная логика создаёт новые объекты.
                        // Вычисляем только отделы под курсором и призрака.
                        let (over, ghost, target) = self.object_drag_preview(cur);
                        self.drag.over = over.clone();
                        self.drag.ghost = ghost;
                        self.drag.drop_target = target;
                    } else {
                        self.update_drag_objects(cur);
                    }
                }
            }
            // Selection box отрисовка (вынесено в selection_box)
            self.handle_selection_box(ui, published);

            // Драг показателя — отрисовка линии (вынесено в metric_drag)
            let _ = self.handle_metric_drag(ui, published);
        }
    }

    /// Кнопку отпустили.
    fn finish_canvas_drag(&mut self, ui: &egui::Ui, published: &Published) {
        // ---- Завершение перетаскивания объекта ----
        if !self.drag.objects.is_empty()
            && !ui.input(|i| i.pointer.button_down(PointerButton::Primary))
        {
            // Если открыт диалог — отменяем драг без перемещения объекта.
            if self.dialogs.metric.is_some() || self.menu.position.is_some() {
                self.cancel_drag();
            } else {
                if self.drag.object_dir.is_some() {
                    // Драг контейнера/показателя как объекта (включая шапку контейнера внутри карточка процесса).
                    self.end_drag_container_or_metric();
                } else {
                    let just_dragged = self.drag.objects.clone();
                    self.end_drag_objects();
                    super::interaction::overlap_notification::compute_and_set_notifications(
                        self,
                        &just_dragged,
                        published,
                    );
                }
            }
        }

        // Завершение перетаскивания показателя (вынесено в metric_drag)
        if self.drag.metric_source.is_some()
            && !ui.input(|i| i.pointer.button_down(PointerButton::Primary))
        {
            let _ = self.handle_metric_drag(ui, published);
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::{pos2, vec2, Event, PointerButton, Pos2, RawInput, Rect};
    use polygram_core::{Command, NodeKind};

    use crate::app::{test_support::test_app, PolygramApp};

    fn frame(context: &egui::Context, app: &mut PolygramApp, time: &mut f64, events: Vec<Event>) {
        *time += 0.4;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1536.0, 864.0))),
            time: Some(*time),
            events,
            ..Default::default()
        };
        context
            .run_ui(input, |ui| app.draw_for_tests(ui))
            .textures_delta
            .clear();
    }

    /// В эфире процесс 226 после переноса перескакивал обратно: его держало уже закрытое меню.
    #[test]
    fn a_process_stays_where_it_was_dropped_after_its_menu_was_closed() {
        let (mut app, directory) = test_app("drag_after_menu");
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut time = 0.0;
        for _ in 0..3 {
            frame(&context, &mut app, &mut time, vec![]);
        }
        // Середина карты: слева её закрывает боковая панель.
        let (zero, one) = (
            app.canvas.cell_to_screen(0, 0),
            app.canvas.cell_to_screen(1, 1),
        );
        let at = [
            ((900.0 - zero.x) / (one.x - zero.x)) as i32,
            ((300.0 - zero.y) / (one.y - zero.y)) as i32,
        ];
        app.apply_cmd(Command::AddObject {
            id: Some("226".to_owned()),
            name: "Процесс".to_owned(),
            kind: NodeKind::Process,
            author: None,
            at: Some(at),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        });
        frame(&context, &mut app, &mut time, vec![]);
        let place = |app: &PolygramApp| {
            let object = app
                .canvas
                .objects
                .iter()
                .find(|object| object.id == "226")
                .unwrap();
            (object.rect.x, object.rect.y)
        };
        let start = place(&app);
        let corner = app.canvas.cell_to_screen(start.0, start.1);
        let header = (0..40)
            .flat_map(|x| (0..20).map(move |y| corner + vec2(x as f32 * 6.0, y as f32 * 3.0)));
        let header = header
            .into_iter()
            .find(|pos| app.header_under(*pos).is_some())
            .expect("шапка процесса на экране");
        let click = |pos: Pos2, button, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        };

        frame(
            &context,
            &mut app,
            &mut time,
            vec![Event::PointerMoved(header)],
        );
        frame(
            &context,
            &mut app,
            &mut time,
            vec![click(header, PointerButton::Secondary, true)],
        );
        frame(
            &context,
            &mut app,
            &mut time,
            vec![click(header, PointerButton::Secondary, false)],
        );
        assert!(app.menu.position.is_some(), "меню открылось");
        frame(&context, &mut app, &mut time, vec![]);
        let escape = Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        frame(&context, &mut app, &mut time, vec![escape]);
        assert!(app.menu.position.is_none(), "меню закрылось");

        frame(
            &context,
            &mut app,
            &mut time,
            vec![click(header, PointerButton::Primary, true)],
        );
        for step in 1..=8 {
            frame(
                &context,
                &mut app,
                &mut time,
                vec![Event::PointerMoved(pos2(
                    header.x + step as f32 * 15.0,
                    header.y + step as f32 * 10.0,
                ))],
            );
        }
        let dropped = place(&app);
        assert_ne!(dropped, start, "процесс едет за мышью");
        frame(
            &context,
            &mut app,
            &mut time,
            vec![click(
                pos2(header.x + 120.0, header.y + 80.0),
                PointerButton::Primary,
                false,
            )],
        );
        frame(&context, &mut app, &mut time, vec![]);
        assert_eq!(
            place(&app),
            dropped,
            "процесс остался там, где его отпустили"
        );
        let saved = app.engine.geometry();
        let saved = saved
            .objects
            .iter()
            .find(|object| object.id == "226")
            .unwrap();
        assert_eq!((saved.rect.x, saved.rect.y), dropped);
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// Связь мышью: строку Результата бросают на соседний Процесс, и число идёт дальше.
    #[test]
    fn a_result_dropped_on_a_process_becomes_its_request_and_carries_the_number() {
        let (mut app, directory) = test_app("drag_metric");
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut time = 0.0;
        for _ in 0..3 {
            frame(&context, &mut app, &mut time, vec![]);
        }
        let (zero, one) = (
            app.canvas.cell_to_screen(0, 0),
            app.canvas.cell_to_screen(1, 1),
        );
        let cell = |x: f32, y: f32| {
            [
                ((x - zero.x) / (one.x - zero.x)) as i32,
                ((y - zero.y) / (one.y - zero.y)) as i32,
            ]
        };
        for (id, name, at) in [
            ("leads", "Лиды", cell(520.0, 260.0)),
            ("sales", "Продажи", cell(1080.0, 260.0)),
        ] {
            crate::app::mcp::commands::execute(&mut app, "create_object", serde_json::json!({ "id": id, "name": name, "kind": "process", "at": at, "icon": "play", "description": name })).unwrap();
        }
        crate::app::mcp::commands::execute(&mut app, "add_metric", serde_json::json!({ "object_id": "leads", "id": "count", "name": "Заявки", "direction": "result", "unit": "заявок", "description": "Заявки" })).unwrap();
        (app.camera_navigation, app.sidebar.pinned) = (Default::default(), false);
        for _ in 0..3 {
            frame(&context, &mut app, &mut time, vec![]);
        }
        let row = app
            .canvas
            .drag_metric_hotspots
            .iter()
            .find(|(id, ..)| id == "leads")
            .expect("строка на экране")
            .3
            .center();
        let target = app
            .canvas
            .objects
            .iter()
            .find(|object| object.id == "sales")
            .unwrap()
            .rect;
        let target = app.canvas.cell_to_screen(target.x, target.y) + vec2(40.0, 40.0);
        let click = |pos: Pos2, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            &context,
            &mut app,
            &mut time,
            vec![Event::PointerMoved(row)],
        );
        frame(&context, &mut app, &mut time, vec![click(row, true)]);
        for step in 1..=8 {
            frame(
                &context,
                &mut app,
                &mut time,
                vec![Event::PointerMoved(
                    row + (target - row) * (step as f32 / 8.0),
                )],
            );
        }
        frame(&context, &mut app, &mut time, vec![click(target, false)]);
        frame(&context, &mut app, &mut time, vec![]);
        let map =
            crate::app::mcp::commands::execute(&mut app, "get_workspace", serde_json::json!({}))
                .unwrap();
        assert_eq!(map["edges"].as_array().map(Vec::len), Some(1), "{map}");
        crate::app::mcp::commands::execute(
            &mut app,
            "update_metric",
            serde_json::json!({ "object_id": "leads", "entry_id": "count", "value": 40 }),
        )
        .unwrap();
        let sales = app
            .canvas
            .objects
            .iter()
            .find(|object| object.id == "sales")
            .unwrap();
        assert_eq!(sales.requests.len(), 1);
        assert_eq!(
            sales.requests[0].value,
            polygram_core::MetricValue::Number(40.0),
            "число дошло"
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

use crate::app::log::LogCategory;
use crate::app::PolygramApp;

/// Диалог переименования отдела (модальное окно).
pub fn rename_dialog(app: &mut PolygramApp, ctx: &egui::Context) {
    let rename_target = app.rename_target.clone();
    let mut do_rename = false;

    // Логируем открытие модального окна переименования только один раз при открытии.
    if let Some(target) = &rename_target {
        if !app.prev_rename_target {
            app.log_event(
                LogCategory::Ui,
                "modal_open",
                Some(target),
                format!("Открыто модальное окно переименования отдела «{target}»"),
                None,
                None,
                true,
            );
            app.prev_rename_target = true;
        }
    } else {
        app.prev_rename_target = false;
    }

    if let Some(target) = &rename_target {
        polygram_canvas::modal::paint_overlay(ctx);
        egui::Window::new("")
            .id(egui::Id::new("rename_department_window"))
            .title_bar(false)
            .drag_area(egui::containers::WindowDrag::Off)
            .frame(crate::app::design::window_frame(&app.canvas.theme))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size([400.0, 180.0])
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                let theme = app.canvas.theme;
                egui::Frame::new().inner_margin(egui::Margin::same(20)).show(ui, |ui| {
                    crate::app::design::window_title(ui, &theme, "Переименовать отдел");
                    ui.add_space(6.0);
                    crate::app::design::muted(ui, &theme, format!("Отдел: {target}"));
                    ui.add_space(12.0);
                    ui.add(egui::TextEdit::singleline(&mut app.rename_input).margin(crate::app::controls::FIELD).desired_width(f32::INFINITY));
                    ui.add_space(16.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::app::design::primary_button(ui, &theme, "Сохранить").clicked() {
                            do_rename = true;
                            app.log_event(
                                LogCategory::Ui,
                                "modal_choice",
                                Some(target),
                                format!("Выбор в модальном окне переименования отдела «{target}»: Сохранить, новое имя «{}»", app.rename_input),
                                None,
                                None,
                                true,
                            );
                        }
                        if crate::app::design::secondary_button(ui, &theme, "Отмена").clicked() {
                            app.log_event(
                                LogCategory::Ui,
                                "modal_choice",
                                Some(target),
                                format!("Выбор в модальном окне переименования отдела «{target}»: Отмена"),
                                None,
                                None,
                                true,
                            );
                            app.rename_target = None;
                            app.rename_input.clear();
                            app.prev_rename_target = false;
                        }
                    });
                });
            });
    }
    if do_rename && !app.rename_input.is_empty() {
        if let Some(target) = app.rename_target.clone() {
            app.apply_cmd(polygram_core::Command::RenameObject {
                object: target,
                name: app.rename_input.clone(),
            });
        }
        app.rename_target = None;
        app.rename_input.clear();
        app.prev_rename_target = false;
    }
}

//! Уведомление «Вышла новая версия» и окно «Обновления» в общих стилях Polygram.

use egui::Margin;

use super::{Stage, CURRENT_VERSION};
use crate::app::{design, PolygramApp};

/// Уведомление в правом верхнем углу окна.
pub(crate) fn render_notification(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(release) = app.updates.notification().cloned() else {
        return;
    };
    let theme = app.canvas.theme;
    let waiting = app.updates.install_requested;
    let error = app.updates.error.clone();
    let automatic = app.updates.installs_itself();
    let mut update = false;
    let mut close = false;
    egui::Area::new(egui::Id::new("update_notification"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, 16.0))
        .show(ctx, |ui| {
            design::window_frame(&theme)
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(300.0);
                    ui.horizontal(|ui| {
                        design::window_title(ui, &theme, "Вышла новая версия");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = design::icon_button(ui, &theme, egui_lucide::Lucide::X, "Закрыть").clicked();
                        });
                    });
                    design::label(ui, &theme, format!("Polygram {}", release.version));
                    if let Some(error) = error {
                        design::muted(ui, &theme, error);
                    }
                    if automatic {
                        design::muted(ui, &theme, "Установится сама, когда Polygram освободится.");
                    }
                    ui.add_space(10.0);
                    if waiting {
                        design::muted(ui, &theme, "Скачивается, затем Polygram перезапустится…");
                    } else {
                        update = design::primary_button(ui, &theme, "Обновить").clicked();
                    }
                });
        });
    if close {
        app.updates.dismissed = Some(release.version);
        app.updates.error = None;
    }
    if update {
        app.request_update(ctx);
    }
}

/// Окно «Обновления»: номер версии и выключатель автообновления.
pub(crate) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    if !app.updates.window_open {
        return;
    }
    let theme = app.canvas.theme;
    let status = status_text(app);
    let mut automatic = app.updates.settings.automatic;
    let mut open = true;
    let mut check = false;
    let mut update = false;
    egui::Window::new("")
        .id(egui::Id::new("updates_window"))
        .title_bar(false)
        .frame(design::window_frame(&theme))
        .default_pos(ctx.viewport_rect().center() - egui::vec2(190.0, 110.0))
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            egui::Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.set_width(348.0);
                ui.horizontal(|ui| {
                    design::window_title(ui, &theme, "Обновления");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if design::icon_button(ui, &theme, egui_lucide::Lucide::X, "Закрыть").clicked() {
                            open = false;
                        }
                    });
                });
                ui.add_space(6.0);
                design::label(ui, &theme, format!("Версия {CURRENT_VERSION}"));
                design::muted(ui, &theme, status);
                if app.updates.enabled {
                    ui.add_space(10.0);
                    ui.checkbox(&mut automatic, "Обновлять автоматически");
                    ui.add_space(10.0);
                    let offered = matches!(app.updates.stage, Stage::Available(_) | Stage::Ready(..));
                    if offered && !app.updates.install_requested {
                        update = design::primary_button(ui, &theme, "Обновить").clicked();
                    } else if app.updates.receiver.is_none() {
                        check = design::secondary_button(ui, &theme, "Проверить").clicked();
                    }
                }
            });
        });
    app.updates.window_open = open;
    if automatic != app.updates.settings.automatic {
        app.updates.set_automatic(automatic);
        if automatic {
            app.updates.check_now();
        }
    }
    if check {
        app.updates.check_now();
    }
    if update {
        app.request_update(ctx);
    }
}

fn status_text(app: &PolygramApp) -> String {
    if !app.updates.enabled {
        return "Polygram запущен из исходников: обновления приходят через git.".to_owned();
    }
    if let Some(error) = &app.updates.error {
        return error.clone();
    }
    match &app.updates.stage {
        Stage::Available(release) => format!("Вышла версия {}.", release.version),
        Stage::Downloading(release) => format!("Скачивается версия {}…", release.version),
        Stage::Ready(release, _) => format!("Версия {} готова к установке.", release.version),
        Stage::Current if app.updates.checking => "Проверяем новую версию…".to_owned(),
        Stage::Current if app.updates.last_check_failed => {
            "Не удалось проверить обновления. Повторим позже.".to_owned()
        }
        Stage::Current => "Новой версии нет.".to_owned(),
    }
}

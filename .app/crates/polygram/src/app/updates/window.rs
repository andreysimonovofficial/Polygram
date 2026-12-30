//! Уведомление «Вышла новая версия» и сведения об обновлениях в настройках.

use egui::Margin;

use super::{Stage, CURRENT_VERSION};
use crate::app::guide;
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
                            close =
                                crate::app::controls::icon(ui, egui_lucide::Lucide::X, "Закрыть")
                                    .clicked();
                        });
                    });
                    design::label(ui, &theme, format!("Polygram {}", release.version));
                    if let Some(error) = error {
                        design::muted(ui, &theme, error);
                    }
                    if automatic {
                        design::muted(ui, &theme, "Установится сама, когда Polygram освободится.");
                    }
                    ui.add_space(8.0);
                    if waiting {
                        design::muted(ui, &theme, "Скачивается, затем Polygram перезапустится…");
                    } else {
                        update = crate::app::controls::main(ui, "Обновить").clicked();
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

/// Версия, состояние обновления и выключатель автообновления в настройках.
pub(crate) fn render(app: &mut PolygramApp, ui: &mut egui::Ui) {
    let theme = app.canvas.theme;
    design::section_title(ui, &theme, format!("Polygram {CURRENT_VERSION}"));
    design::muted(ui, &theme, status_text(app));
    if !app.updates.enabled {
        return;
    }
    ui.add_space(8.0);
    let offered = matches!(app.updates.stage, Stage::Available(_) | Stage::Ready(..));
    if offered && !app.updates.install_requested {
        if crate::app::controls::main(ui, "Обновить").clicked() {
            app.request_update(&ui.ctx().clone());
        }
    } else if app.updates.receiver.is_none()
        && crate::app::controls::plain(ui, "Проверить").clicked()
    {
        app.updates.check_now();
    }
    ui.add_space(12.0);
    let mut automatic = app.updates.settings.automatic;
    let choice = crate::app::controls::checkbox(ui, &mut automatic, "Обновлять автоматически");
    guide::mark_response(ui, "setting:update", &choice);
    if choice.changed() {
        app.updates.set_automatic(automatic);
        if automatic {
            app.updates.check_now();
        }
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

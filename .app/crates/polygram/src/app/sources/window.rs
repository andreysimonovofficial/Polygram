//! Окно «Подключения»: откуда показатели карты сами получают значения.

mod connect;
mod list;
mod values;

use crate::app::controls;
use egui::{Align, Context, Layout, Margin, Ui};
use egui_lucide::Lucide;
use polygram_canvas::modal::{modal_frame, paint_overlay, MODAL_TEXT};

use super::model::SourceConfig;
use crate::app::sidebar::style;
use crate::app::PolygramApp;

const WIDTH: f32 = 560.0;

/// Что сейчас показывает окно.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    List,
    New,
    /// Ключ, вход или ссылка: черновик лежит в `ui.editor`.
    Connect,
    /// Значения одного подключения.
    Values(String),
    /// Вопрос перед отключением или удалением.
    Remove(String),
}

/// Текущий шаг; исчезнувшее подключение возвращает к списку.
fn current(app: &mut PolygramApp) -> Option<Step> {
    connect::advance(app);
    if app.sources.ui.window == Some(Step::New) {
        if let Some(draft) = app.sources.ui.ready.take() {
            app.sources.ui.editor = Some(draft);
            app.sources.ui.window = Some(Step::Connect);
        }
    }
    let gone = |id: &String| app.sources.registry().get(id).is_none();
    Some(match app.sources.ui.window.clone()? {
        Step::Values(id) | Step::Remove(id) if gone(&id) => Step::List,
        Step::Connect if app.sources.ui.editor.is_none() => Step::List,
        step => step,
    })
}

fn back(app: &PolygramApp, step: &Step) -> Option<Step> {
    match step {
        Step::List => None,
        Step::Connect
            if app
                .sources
                .ui
                .editor
                .as_ref()
                .is_some_and(|draft| draft.is_new) =>
        {
            Some(Step::New)
        }
        Step::New | Step::Connect | Step::Values(_) | Step::Remove(_) => Some(Step::List),
    }
}

fn body(ui: &mut Ui, app: &mut PolygramApp, step: &Step, next: &mut Option<Step>) {
    match step {
        Step::List => list::render(ui, app, next),
        Step::New => list::render_new(ui, app, next),
        Step::Connect => connect::render(ui, app, next),
        Step::Values(id) => values::render(ui, app, id, next),
        Step::Remove(id) => list::render_remove(ui, app, id, next),
    }
}

fn settle(app: &mut PolygramApp, step: &Step, next: Option<Step>) {
    if next.as_ref() != Some(step) {
        app.sources.ui.error = None;
        app.sources.ui.search.clear();
        if next != Some(Step::Connect) {
            app.sources.ui.editor = None;
        }
    }
    if next.is_none() {
        app.sources.ui.pending_binding = None;
        app.sources.ui.process = None;
    }
    app.sources.ui.window = next;
}

/// Раздел «Подключения» в настройках: те же шаги без отдельного окна.
pub(crate) fn section(app: &mut PolygramApp, ui: &mut Ui) {
    app.sources.ui.window.get_or_insert(Step::List);
    let Some(step) = current(app) else { return };
    let mut next = Some(step.clone());
    ui.spacing_mut().item_spacing.y = 8.0;
    if step != Step::List {
        let back = back(app, &step);
        ui.horizontal(|ui| {
            if controls::icon(ui, Lucide::ArrowLeft, "Назад").clicked() {
                next = back;
            }
            ui.add(
                egui::Label::new(
                    egui::RichText::new(title(app, &step))
                        .font(style::semibold(16.0))
                        .color(MODAL_TEXT),
                )
                .truncate(),
            );
        });
    }
    body(ui, app, &step, &mut next);
    // Привязка к показателю закончена: раздел остаётся открытым.
    settle(app, &step, next.or(Some(Step::List)));
}

pub fn render(app: &mut PolygramApp, ctx: &Context) {
    if app.settings_window.is_open() {
        return;
    }
    let Some(step) = current(app) else { return };
    paint_overlay(ctx);
    let screen = ctx.viewport_rect();
    let width = WIDTH.min(screen.width() - 24.0);
    let mut next = Some(step.clone());
    egui::Window::new("sources_window")
        .id(egui::Id::new("sources_window"))
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .fixed_size([width, 0.0])
        .frame(modal_frame().inner_margin(Margin::same(24)))
        .show(ctx, |ui| {
            ui.set_width(width - 40.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            let back = back(app, &step);
            ui.horizontal(|ui| {
                if back.is_some() && controls::icon(ui, Lucide::ArrowLeft, "Назад").clicked() {
                    next = back;
                }
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(title(app, &step))
                            .font(style::semibold(16.0))
                            .color(MODAL_TEXT),
                    )
                    .truncate(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if controls::icon(ui, Lucide::X, "Закрыть").clicked() {
                        next = None;
                    }
                });
            });
            let room = (screen.height() - 190.0).max(160.0);
            egui::ScrollArea::vertical()
                .max_height(room)
                .min_scrolled_height(room)
                .show(ui, |ui| {
                    ui.set_width(width - 40.0);
                    body(ui, app, &step, &mut next);
                });
        });
    if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        next = None;
    }
    settle(app, &step, next);
}

fn title(app: &PolygramApp, step: &Step) -> String {
    match step {
        Step::List => match pending_title(app) {
            Some(name) => format!("Откуда брать «{name}»"),
            None => "Подключения".to_owned(),
        },
        Step::New => "Что подключить?".to_owned(),
        Step::Connect => app
            .sources
            .ui
            .editor
            .as_ref()
            .map(|draft| service_title(&draft.config))
            .unwrap_or_default(),
        Step::Values(id) | Step::Remove(id) => app
            .sources
            .registry()
            .get(id)
            .map(source_name)
            .unwrap_or_default(),
    }
}

/// Показатель, для которого человек выбирает источник.
fn pending_title(app: &PolygramApp) -> Option<String> {
    let binding = app.sources.ui.pending_binding.as_ref()?;
    let (_, entry) = app
        .engine
        .find_entry(&binding.object, &binding.entry)
        .ok()?;
    let hierarchy = app.engine.hierarchy();
    Some(
        hierarchy
            .metric_def(hierarchy.object_metric(entry).metric_def)
            .name
            .clone(),
    )
}

fn service_title(source: &SourceConfig) -> String {
    if source.name.trim().is_empty() {
        super::catalog::Service::of(source).name().to_owned()
    } else {
        source.name.clone()
    }
}

pub(crate) fn source_name(source: &SourceConfig) -> String {
    if source.name.trim().is_empty() {
        "Без названия".to_owned()
    } else {
        source.name.clone()
    }
}

fn problem(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .font(style::regular(14.0))
            .color(style::LIVE_RED),
    );
}

fn footer(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    ui.add_space(4.0);
    // Высота задана: иначе ряд занял бы всё свободное место окна.
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 32.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            contents(ui);
        },
    );
}

#[cfg(test)]
mod tests;

//! Главное окно источников: компоновка независимых панелей.

mod action;
mod awaiting_bindings;
mod binding_picker;
mod complete_pending_binding;
mod delete_confirmation;
mod header;
mod search;
mod selected_source;
mod selection;
mod source_list;
mod source_name;

#[cfg(test)]
mod tests;

use egui::Margin;
use polygram_core::runtime::Published;

use super::binding_targets::{awaiting_targets, local_targets};
use super::editor_window;
use crate::app::{design, PolygramApp};

pub(crate) use action::Action;
pub(crate) use source_name::source_name;

const SCREEN_MARGIN: f32 = 24.0;
const DEFAULT_WINDOW_WIDTH: f32 = 860.0;
const MIN_WINDOW_WIDTH: f32 = 680.0;
const WINDOW_FRAME_STROKE: f32 = 1.0;

/// Отображает окно источников и связанные модальные сценарии.
pub fn render(app: &mut PolygramApp, ctx: &egui::Context, published: &Published) {
    let mut actions = Vec::new();
    if app.sources.ui.view.open {
        selection::ensure_selection(app);
        let sources = app.sources.registry().sources().to_vec();
        let selected_source = app
            .sources
            .ui
            .view
            .selected_source
            .as_ref()
            .and_then(|id| sources.iter().find(|source| source.id == *id))
            .cloned();
        let targets = local_targets(&app.engine, &published.geometry);
        let awaiting = awaiting_targets(&app.engine, &published.geometry, app.sources.registry());
        let window_id = egui::Id::new("sources_window");
        let screen_rect = ctx.viewport_rect();
        let available_width = (screen_rect.width() - 2.0 * SCREEN_MARGIN).max(1.0);
        let min_width = MIN_WINDOW_WIDTH.min(available_width);
        let width = app
            .sources
            .ui
            .view
            .window_size
            .map(|[width, _]| width)
            .unwrap_or(DEFAULT_WINDOW_WIDTH)
            .clamp(min_width, available_width);
        let height = (screen_rect.height() - 2.0 * SCREEN_MARGIN).max(1.0);
        let top = screen_rect.top() + SCREEN_MARGIN;
        let mut window = egui::Window::new("")
            .id(window_id)
            .title_bar(false)
            .drag_area(egui::containers::WindowDrag::Off)
            .frame(design::window_frame(&app.canvas.theme))
            .default_size([width, height])
            .min_width(min_width)
            .max_width(available_width)
            .min_height(height)
            .max_height(height)
            .resizable(true)
            .collapsible(false);
        if let Some([x, _]) = app.sources.ui.view.window_position {
            window = window.current_pos([
                x.clamp(
                    screen_rect.left() + SCREEN_MARGIN,
                    (screen_rect.right() - SCREEN_MARGIN - width)
                        .max(screen_rect.left() + SCREEN_MARGIN),
                ),
                top,
            ]);
        } else {
            window = window.default_pos([screen_rect.center().x - width / 2.0, top]);
        }
        let response = window.show(ctx, |ui| {
            ui.set_width((width - 2.0 * WINDOW_FRAME_STROKE).max(1.0));
            let header_dragged = header::render_header(ui, app, &mut actions, window_id);
            egui::Frame::new()
                .inner_margin(Margin {
                    left: 20,
                    top: 0,
                    right: 20,
                    bottom: 20,
                })
                .show(ui, |ui| {
                    search::render_search(ui, app, width);
                    ui.add_space(12.0);
                    egui::ScrollArea::vertical()
                        .id_salt("sources_content_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            awaiting_bindings::render_awaiting_bindings(
                                ui,
                                app,
                                &sources,
                                &targets,
                                &awaiting,
                                width,
                                &mut actions,
                            );
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(250.0);
                                    source_list::render_source_list(
                                        ui,
                                        app,
                                        &sources,
                                        &mut actions,
                                    );
                                });
                                ui.add_space(12.0);
                                ui.vertical(|ui| {
                                    if let Some(source) = selected_source {
                                        selected_source::render_selected_source(
                                            ui,
                                            app,
                                            &source,
                                            &targets,
                                            &mut actions,
                                        );
                                    } else {
                                        design::empty_state(
                                            ui,
                                            &app.canvas.theme,
                                            "Добавьте первый источник",
                                        );
                                    }
                                });
                            });
                        });
                });
            header_dragged
        });
        if let Some(response) = response {
            let rect = response.response.rect;
            if response.inner != Some(true) {
                let min_left = screen_rect.left() + SCREEN_MARGIN;
                let max_left = (screen_rect.right() - SCREEN_MARGIN - rect.width()).max(min_left);
                app.sources.ui.view.window_position =
                    Some([rect.left().clamp(min_left, max_left), rect.top()]);
            }
            app.sources.ui.view.window_size = Some([rect.width(), rect.height()]);
        }
    }

    action::apply_actions(app, actions);
    delete_confirmation::render_delete_confirmation(app, ctx);
    editor_window::render(app, ctx);
}

use egui::{CornerRadius, Rect, Sense, Stroke, StrokeKind, Vec2};

use super::super::model::SourceConfig;
use super::source_name;
use super::Action;
use crate::app::{design, PolygramApp};

pub(super) fn render_source_list(
    ui: &mut egui::Ui,
    app: &mut PolygramApp,
    sources: &[SourceConfig],
    actions: &mut Vec<Action>,
) {
    let theme = &app.canvas.theme;
    let search = app.sources.ui.view.search.to_lowercase();
    for source in sources.iter().filter(|source| {
        search.is_empty()
            || source.name.to_lowercase().contains(&search)
            || source.metrics.iter().any(|metric| {
                metric.name.to_lowercase().contains(&search)
                    || metric.path.to_lowercase().contains(&search)
            })
    }) {
        let selected = app.sources.ui.view.selected_source.as_ref() == Some(&source.id);
        let frame = design::panel_frame(theme, selected).show(ui, |ui| {
            ui.horizontal(|ui| {
                source_icon_box(ui, theme, source);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    design::section_title(ui, theme, source_name(source));
                    ui.horizontal(|ui| {
                        design::status_dot(ui, source_status_color(app, source));
                        design::muted(ui, theme, source_status_text(app, source));
                    });
                });
            });
        });
        let response = ui.interact(
            frame.response.rect,
            egui::Id::new(("source_card", &source.id)),
            Sense::click(),
        );
        if response.hovered() {
            ui.painter().rect_stroke(
                frame.response.rect,
                CornerRadius::same(6),
                Stroke::new(
                    1.0,
                    if selected {
                        theme.accent
                    } else {
                        theme.border_hover
                    },
                ),
                StrokeKind::Outside,
            );
        }
        if response.clicked() {
            actions.push(Action::SelectSource(source.id.clone()));
        }
        ui.add_space(8.0);
    }
    if sources.is_empty() {
        design::empty_state(ui, theme, "Пока нет подключений");
    }
}

fn source_icon_box(ui: &mut egui::Ui, theme: &polygram_canvas::Theme, source: &SourceConfig) {
    let rect = Rect::from_center_size(ui.cursor().min + Vec2::splat(16.0), Vec2::splat(32.0));
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), theme.input_bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, theme.card_border),
        StrokeKind::Outside,
    );
    design::paint_icon(
        ui,
        rect.shrink(8.0),
        design::source_icon(&source.icon),
        theme.accent,
    );
    ui.advance_cursor_after_rect(rect);
}

fn source_status_text(app: &PolygramApp, source: &SourceConfig) -> String {
    if app.sources.is_in_flight(&source.id) {
        "Синхронизация…".to_owned()
    } else if source.deleted {
        "Отключён".to_owned()
    } else if source.last_error.is_some() {
        "Ошибка соединения".to_owned()
    } else if let Some(last) = source.last_sync {
        format!("Обновлено {}", last.format("%H:%M:%S"))
    } else {
        "Ожидает подключения".to_owned()
    }
}

fn source_status_color(app: &PolygramApp, source: &SourceConfig) -> egui::Color32 {
    let theme = &app.canvas.theme;
    if app.sources.is_in_flight(&source.id) {
        theme.status_warning
    } else if source.deleted {
        theme.text_dim
    } else if source.last_error.is_some() {
        theme.status_deficit
    } else if source.last_sync.is_some() {
        theme.status_ok
    } else {
        theme.text_dim
    }
}

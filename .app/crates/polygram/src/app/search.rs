//! Поиск объектов по названию или ID и переход камеры к результату.

use polygram_core::{NodeKind, ObjectGeom};

use super::{design, sidebar::catalog::TargetKind, PolygramApp};

/// Временное состояние окна поиска; запрос не сохраняется между запусками.
#[derive(Default)]
pub struct SearchState {
    pub open: bool,
    query: String,
    focus_requested: bool,
}

impl SearchState {
    /// Открыть окно и подготовить фокус в поле ввода.
    pub fn open(&mut self) {
        self.open = true;
        self.focus_requested = true;
    }
}

/// Отфильтровать видимые Отделы и Процессы без учёта регистра и символа # в ID.
pub fn matching_objects<'a>(objects: &'a [ObjectGeom], query: &str) -> Vec<&'a ObjectGeom> {
    let normalized = query.trim().to_lowercase();
    let id_query = normalized.trim_start_matches('#');
    objects
        .iter()
        .filter(|object| matches!(object.kind, NodeKind::Department | NodeKind::Process))
        .filter(|object| {
            normalized.is_empty()
                || object.name.to_lowercase().contains(&normalized)
                || (!id_query.is_empty() && object.id.to_lowercase().contains(id_query))
        })
        .collect()
}

/// Нарисовать окно поиска и центрировать выбранный результат.
pub fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    if !app.search.open {
        return;
    }
    let mut open = app.search.open;
    let mut selected = None;
    egui::Window::new("polygram_object_search")
        .title_bar(false)
        .collapsible(false)
        .resizable(true)
        .default_size([420.0, 380.0])
        .default_pos(ctx.viewport_rect().center() - egui::Vec2::new(210.0, 190.0))
        .frame(design::window_frame(&app.canvas.theme))
        .open(&mut open)
        .show(ctx, |ui| {
            let theme = &app.canvas.theme;
            egui::Frame::new().inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    design::window_title(ui, theme, "Поиск");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if design::icon_button(ui, theme, egui_lucide::Lucide::X, "Закрыть").clicked() {
                            app.search.open = false;
                        }
                    });
                });
                ui.add_space(14.0);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut app.search.query)
                        .hint_text("Название или ID, например #284")
                        .desired_width(f32::INFINITY),
                );
                if app.search.focus_requested {
                    response.request_focus();
                    app.search.focus_requested = false;
                }
                design::muted(ui, theme, "Нажмите на результат, чтобы центрировать камеру.");
                ui.add_space(10.0);
                let results = matching_objects(&app.canvas.objects, &app.search.query);
                let catalog = app.sidebar.catalog.clone();
                // Показателей много: они появляются, когда их ищут.
                let query = app.search.query.trim();
                let metrics = if query.is_empty() { Vec::new() } else { catalog.find(query, TargetKind::Metric) };
                if results.is_empty() && metrics.is_empty() {
                    design::empty_state(ui, theme, "Ничего не найдено");
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for object in results.into_iter().take(100) {
                        let kind = match object.kind {
                            NodeKind::Department => "Отдел",
                            NodeKind::Process => "Процесс",
                            _ => "Объект",
                        };
                        let response = ui.selectable_label(
                            false,
                            egui::RichText::new(format!("{kind} · {} · #{}", object.name, object.id))
                                .size(13.0)
                                .color(theme.text),
                        );
                        if response.clicked() {
                            selected = Some(object.id.clone());
                        }
                        ui.add_space(4.0);
                    }
                    for metric in metrics.into_iter().take(100) {
                        let text = egui::RichText::new(format!("Показатель · {} · #{}", metric.name, metric.id)).size(13.0).color(theme.text);
                        if ui.selectable_label(false, text).on_hover_text(catalog.place(metric)).clicked() {
                            selected = catalog.owner(&metric.id).map(|owner| owner.id.clone());
                        }
                        ui.add_space(4.0);
                    }
                });
            });
        });
    app.search.open &= open;
    if let Some(object_id) = selected {
        app.focus_object(object_id);
        app.search.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_canvas::Canvas;

    #[test]
    fn search_matches_name_and_numeric_id_with_hash() {
        let mut canvas = Canvas::new();
        let first = canvas.add_process(100, 80, "YouTube");
        canvas.objects.iter_mut().find(|object| object.id == first).unwrap().id = "284".to_owned();
        let objects = canvas.objects.clone();
        assert_eq!(matching_objects(&objects, "youtube").len(), 1);
        assert_eq!(matching_objects(&objects, "#284").len(), 1);
        assert_eq!(matching_objects(&objects, "28").len(), 1);
        assert!(matching_objects(&objects, "missing").is_empty());
    }
}

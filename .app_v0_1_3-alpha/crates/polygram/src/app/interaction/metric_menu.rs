//! Контекстное меню и отдельное редактирование конкретного показателя.

use polygram_core::{Command, Direction, MetricValue, Scope};
use polygram_core::runtime::Published;

use crate::app::dialogs::{MetricEditDialog, MetricTarget};
use crate::app::{actions, design, persistence, PolygramApp};

use super::add_metric::parse_metric_value;

/// Показать пункты «Изменить» и «Удалить» для записи под правым кликом.
pub fn render_menu(app: &mut PolygramApp, ctx: &egui::Context, published: &Published) {
    let Some(target) = app.right_click_metric.clone() else {
        return;
    };
    let Some(position) = app.right_click else {
        return;
    };
    let mut close = ctx.input(|input| input.pointer.primary_clicked()) && !app.menu_just_opened;
    let mut edit = false;
    let mut delete = false;
    egui::Window::new("metric_context_menu")
        .title_bar(false)
        .fixed_pos(position)
        .movable(false)
        .resizable(false)
        .collapsible(false)
        .frame(design::window_frame(&app.canvas.theme))
        .show(ctx, |ui| {
            let theme = &app.canvas.theme;
            egui::Frame::new().inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(150.0);
                if design::secondary_button(ui, theme, "Изменить").clicked() {
                    edit = true;
                }
                ui.add_space(6.0);
                if design::secondary_button(ui, theme, "Удалить").clicked() {
                    delete = true;
                }
            });
        });
    app.menu_just_opened = false;
    if edit {
        open_editor(app, published, &target);
        close = true;
    }
    if delete {
        let _ = actions::delete_metric_request(app, &target.object_id, &target.entry_id);
        close = true;
    }
    if close {
        app.right_click = None;
        app.right_click_object = None;
        app.right_click_metric = None;
    }
}

/// Нарисовать модальное окно изменения названия, значения и единицы записи.
pub fn render_editor(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(snapshot) = app.dialogs.metric_edit.clone() else {
        return;
    };
    let mut save = false;
    let mut cancel = false;
    egui::Modal::new(egui::Id::unique("metric_context_editor"))
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .frame(design::window_frame(&app.canvas.theme))
        .show(ctx, |ui| {
            ui.set_width(420.0);
            let theme = &app.canvas.theme;
            egui::Frame::new().inner_margin(egui::Margin::same(20)).show(ui, |ui| {
                design::window_title(ui, theme, "Изменить показатель");
                ui.add_space(16.0);
                if let Some(dialog) = app.dialogs.metric_edit.as_mut() {
                    design::field_label(ui, theme, "Название");
                    ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(f32::INFINITY));
                    ui.add_space(10.0);
                    design::field_label(
                        ui,
                        theme,
                        match snapshot.target.direction {
                            Direction::Request => "Требуемое значение",
                            Direction::Result => "Значение",
                        },
                    );
                    ui.add(egui::TextEdit::singleline(&mut dialog.value).desired_width(f32::INFINITY));
                    ui.add_space(10.0);
                    design::field_label(ui, theme, "Единица измерения");
                    ui.add(egui::TextEdit::singleline(&mut dialog.unit).desired_width(f32::INFINITY));
                    if let Some(error) = &dialog.error {
                        ui.add_space(10.0);
                        ui.colored_label(theme.status_deficit, error);
                    }
                }
                ui.add_space(18.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if design::primary_button(ui, theme, "Сохранить").clicked() {
                        save = true;
                    }
                    if design::secondary_button(ui, theme, "Отмена").clicked() {
                        cancel = true;
                    }
                });
            });
        });
    if cancel {
        app.dialogs.metric_edit = None;
    } else if save {
        match apply_editor(app, &snapshot) {
            Ok(()) => app.dialogs.metric_edit = None,
            Err(error) => {
                if let Some(dialog) = app.dialogs.metric_edit.as_mut() {
                    dialog.error = Some(error);
                }
            }
        }
    }
}

fn open_editor(app: &mut PolygramApp, published: &Published, target: &MetricTarget) {
    let Some(object) = published
        .geometry
        .objects
        .iter()
        .find(|object| object.id == target.object_id)
    else {
        return;
    };
    let entries = match target.direction {
        Direction::Request => &object.requests,
        Direction::Result => &object.results,
    };
    let Some(entry) = entries.iter().find(|entry| entry.name == target.entry_id) else {
        return;
    };
    let Ok((_, entry_ix)) = app.engine.find_entry(&target.object_id, &target.entry_id) else {
        return;
    };
    let definition_ix = app.engine.hierarchy().object_metric(entry_ix).metric_def;
    let definition = app.engine.hierarchy().metric_def(definition_ix);
    let value = match target.direction {
        Direction::Request => published.dynamic.required[entry_ix.idx()].clone(),
        Direction::Result => published.dynamic.value[entry_ix.idx()].clone(),
    };
    app.dialogs.metric_edit = Some(MetricEditDialog {
        target: target.clone(),
        name: entry.title.clone(),
        value: display_value(&value),
        unit: definition.unit.clone(),
        kind: definition.kind,
        error: None,
    });
}

fn apply_editor(app: &mut PolygramApp, dialog: &MetricEditDialog) -> Result<(), String> {
    let name = dialog.name.trim().to_owned();
    if name.is_empty() {
        return Err("Введите название показателя".to_owned());
    }
    let (_, entry_ix) = app
        .engine
        .find_entry(&dialog.target.object_id, &dialog.target.entry_id)
        .map_err(|error| error.to_string())?;
    let definition_ix = app.engine.hierarchy().object_metric(entry_ix).metric_def;
    let definition_id = app.engine.hierarchy().metric_def(definition_ix).ext_id.clone();
    let value = parse_metric_value(&dialog.value, dialog.kind);
    let mut commands = vec![
        Command::RenameMetricEntry {
            object: dialog.target.object_id.clone(),
            entry: dialog.target.entry_id.clone(),
            name,
        },
        Command::SetMetricDefUnit {
            metric_def: definition_id,
            unit: dialog.unit.trim().to_owned(),
        },
    ];
    commands.push(match dialog.target.direction {
        Direction::Request => Command::SetRequired {
            object: dialog.target.object_id.clone(),
            entry: dialog.target.entry_id.clone(),
            required: value,
        },
        Direction::Result => Command::SetValue {
            object: dialog.target.object_id.clone(),
            entry: dialog.target.entry_id.clone(),
            value,
        },
    });
    if let Err((index, error)) = app.engine.apply_batch(Scope::Root, commands) {
        app.sync_canvas_from_engine();
        persistence::save_now_result(app)?;
        return Err(format!("Изменение {} не выполнено: {error}", index + 1));
    }
    app.sync_canvas_from_engine();
    persistence::save_now_result(app)
}

fn display_value(value: &MetricValue) -> String {
    if value.is_null() {
        String::new()
    } else {
        format!("{value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polygram_core::{Engine, MetricKind, NodeKind};
    use crate::app::persistence::set_path_for_tests;
    use crate::app::sources::model::unique_id;

    #[test]
    fn context_editor_preserves_entry_id_and_updates_title_and_value() {
        let directory = std::env::temp_dir().join(unique_id("polygram_metric_editor_test"));
        std::fs::create_dir_all(&directory).unwrap();
        let mut app = PolygramApp::new();
        set_path_for_tests(&mut app, directory.join("polygram.workspace.json"));
        app.engine = Engine::new();
        app.engine.apply_batch(Scope::Root, vec![
            Command::AddObject {
                id: Some("001".to_owned()), name: "YouTube".to_owned(), kind: NodeKind::Process,
                author: None, at: Some([100, 80]), parent: None, direction: None,
            },
            Command::AddMetricDef {
                id: Some("views".to_owned()), name: "Просмотры".to_owned(),
                kind: MetricKind::Number, unit: String::new(), api: None,
            },
            Command::AddMetricEntry {
                object: "001".to_owned(), dir: Direction::Result, id: Some("views".to_owned()),
                metric_def: "views".to_owned(), name: "Просмотры".to_owned(),
                value: MetricValue::Number(1.0), required: MetricValue::Null, max: None,
                fact: MetricValue::Null,
            },
        ]).unwrap();
        app.sync_canvas_from_engine();
        let target = MetricTarget {
            object_id: "001".to_owned(), direction: Direction::Result, entry_id: "views".to_owned(),
        };
        let published = app.published().clone();
        open_editor(&mut app, &published, &target);
        let mut dialog = app.dialogs.metric_edit.clone().unwrap();
        assert_eq!(dialog.name, "Просмотры");
        dialog.name = "Просмотры видео".to_owned();
        dialog.value = "42".to_owned();
        dialog.unit = "просмотров".to_owned();
        apply_editor(&mut app, &dialog).unwrap();
        let object = app.canvas.objects.iter().find(|object| object.id == "001").unwrap();
        assert_eq!(object.results[0].name, "views");
        assert_eq!(object.results[0].title, "Просмотры видео");
        assert_eq!(object.results[0].value, MetricValue::Number(42.0));
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

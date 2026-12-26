//! Контекстное меню и отдельное редактирование конкретного показателя.

use polygram_canvas::modal::{footer, header, modal_frame, paint_overlay};
use polygram_core::runtime::Published;
use polygram_core::{Command, Direction, MetricValue, Scope};

use crate::app::dialogs::{MetricEditDialog, MetricTarget};
use crate::app::sources::model::MetricBinding;
use crate::app::{actions, design, persistence, PolygramApp};

use super::add_metric::{fields, parse_metric_value};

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
    let theme = app.canvas.theme.clone();
    let items = [
        ("Изменить", egui_lucide::Lucide::Pencil),
        ("Удалить", egui_lucide::Lucide::Trash),
    ];
    let style = ctx.style_of(egui::Theme::Dark);
    let font_id = egui::TextStyle::Button.resolve(&style);
    let button_padding = style.spacing.button_padding;
    let max_text_width = ctx.fonts_mut(|fonts| {
        items
            .iter()
            .map(|(text, _)| {
                fonts
                    .layout_no_wrap(text.to_string(), font_id.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            })
            .fold(0.0, f32::max)
    });
    let menu_width = 16.0 + 8.0 + max_text_width + 2.0 * button_padding.x;
    let item_height = (font_id.size + 2.0 * button_padding.y) * 1.5;
    let screen = ctx.viewport_rect();
    let margin = theme.menu_frame_margin;
    let max_x =
        (screen.right() - menu_width - margin.left as f32 - margin.right as f32).max(screen.left());
    let max_y = (screen.bottom()
        - item_height * items.len() as f32
        - margin.top as f32
        - margin.bottom as f32)
        .max(screen.top());
    let clamped_position = egui::pos2(
        position.x.clamp(screen.left(), max_x),
        position.y.clamp(screen.top(), max_y),
    );

    egui::Window::new("metric_context_menu")
        .id(egui::Id::new("metric_context_menu"))
        .title_bar(false)
        .fixed_pos(clamped_position)
        .movable(false)
        .resizable(false)
        .collapsible(false)
        .frame(
            egui::Frame::new()
                .fill(theme.menu_frame_fill)
                .stroke(egui::Stroke::new(
                    theme.menu_frame_stroke_width,
                    theme.menu_frame_stroke_color,
                ))
                .corner_radius(theme.menu_frame_rounding)
                .inner_margin(theme.menu_frame_margin)
                .shadow(theme.shadow),
        )
        .show(ctx, |ui| {
            for (text, icon) in items {
                if design::context_menu_item(ui, &theme, text, icon, menu_width, item_height)
                    .clicked()
                {
                    match text {
                        "Изменить" => edit = true,
                        "Удалить" => delete = true,
                        _ => {}
                    }
                }
            }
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

/// Нарисовать фирменное горизонтальное окно изменения существующего Показателя.
pub fn render_editor(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(snapshot) = app.dialogs.metric_edit.clone() else {
        return;
    };
    let process_name = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == snapshot.target.object_id)
        .map(|object| object.name.clone())
        .unwrap_or_else(|| snapshot.target.object_id.clone());
    let container_type = match snapshot.target.direction {
        Direction::Request => "ЗАПРОС",
        Direction::Result => "РЕЗУЛЬТАТ",
    };
    let label = format!("Изменить Показатель в {container_type}");
    let mut save = false;
    let mut cancel = false;
    let window_height = (if snapshot.error.is_some() {
        225.0
    } else {
        197.0
    }) + 72.0;

    paint_overlay(ctx);
    let screen_rect = ctx.viewport_rect();
    let center_pos = egui::pos2(
        screen_rect.center().x - 270.0,
        screen_rect.center().y - window_height / 2.0,
    );
    egui::Window::new("metric_context_editor")
        .id(egui::Id::new("metric_context_editor"))
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .fixed_size([540.0, window_height])
        .fixed_pos(center_pos)
        .frame(modal_frame())
        .show(ctx, |ui| {
            if header(ui, &process_name, &label, None) {
                cancel = true;
            }

            let dialogs = &mut app.dialogs;
            let sources = &mut app.sources;
            if let Some(dialog) = dialogs.metric_edit.as_mut() {
                let binding = editor_binding(&dialog.target);
                fields::render_metric_form(
                    ui,
                    ctx,
                    fields::MetricForm {
                        kind: &mut dialog.kind,
                        name: &mut dialog.name,
                        description: &mut dialog.description,
                        value: &mut dialog.value,
                        unit: &mut dialog.unit,
                        date: &mut dialog.date,
                        date_popup_open: &mut dialog.date_popup_open,
                        time: &mut dialog.time,
                    },
                    false,
                    || sources.open_for_binding(binding.clone()),
                );
            }
            if let Some(error) = app
                .dialogs
                .metric_edit
                .as_ref()
                .and_then(|dialog| dialog.error.as_ref())
            {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    ui.colored_label(app.canvas.theme.status_deficit, error);
                });
            }

            ui.add_space(12.0);
            if footer(ui) {
                save = true;
            }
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
    let entry_ix = polygram_core::EntryIx(entry.ix);
    let definition_ix = app.engine.hierarchy().object_metric(entry_ix).metric_def;
    let definition = app.engine.hierarchy().metric_def(definition_ix);
    let value = match target.direction {
        Direction::Request => published.dynamic.required[entry_ix.idx()].clone(),
        Direction::Result => published.dynamic.value[entry_ix.idx()].clone(),
    };
    let (date, time) = match &value {
        MetricValue::Date(date_time) if date_time.time() == chrono::NaiveTime::MIN => {
            (Some(date_time.date_naive()), None)
        }
        MetricValue::Date(date_time) | MetricValue::Deadline(date_time) => (Some(date_time.date_naive()), Some(date_time.time())),
        _ => (None, None),
    };
    app.dialogs.metric_edit = Some(MetricEditDialog {
        target: target.clone(),
        name: entry.title.clone(),
        description: entry.description.clone(),
        value: display_value(&value),
        original_value: value,
        unit: definition.unit.clone(),
        kind: definition.kind,
        date,
        date_popup_open: false,
        time,
        error: None,
    });
}

/// Привязка источника всегда относится к редактируемой существующей записи.
fn editor_binding(target: &MetricTarget) -> MetricBinding {
    MetricBinding {
        object: target.object_id.clone(),
        entry: target.entry_id.clone(),
    }
}

fn apply_editor(app: &mut PolygramApp, dialog: &MetricEditDialog) -> Result<(), String> {
    let name = dialog.name.trim().to_owned();
    if name.is_empty() {
        return Err("Введите название показателя".to_owned());
    }
    let (_, entry_ix) = app
        .engine
        .find_entry_in_direction(
            &dialog.target.object_id,
            &dialog.target.entry_id,
            dialog.target.direction,
        )
        .map_err(|error| error.to_string())?;
    let definition_ix = app.engine.hierarchy().object_metric(entry_ix).metric_def;
    let definition_id = app
        .engine
        .hierarchy()
        .metric_def(definition_ix)
        .ext_id
        .clone();
    let value = if dialog.value == display_value(&dialog.original_value) {
        dialog.original_value.clone()
    } else {
        let value = parse_metric_value(&dialog.value, dialog.kind);
        if value.is_null() && !dialog.value.trim().is_empty() {
            return Err("Такое значение не подходит этому типу показателя".to_owned());
        }
        value
    };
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
    commands.push(Command::SetEntryDescription {
        object: dialog.target.object_id.clone(),
        entry: dialog.target.entry_id.clone(),
        direction: dialog.target.direction,
        description: dialog.description.trim().to_owned(),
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
    use crate::app::id::unique_id;
    use crate::app::persistence::set_path_for_tests;
    use polygram_core::{Engine, MetricKind, NodeKind};

    #[test]
    fn context_editor_preserves_entry_id_and_updates_title_and_value() {
        let directory = std::env::temp_dir().join(unique_id("polygram_metric_editor_test"));
        std::fs::create_dir_all(&directory).unwrap();
        let mut app = PolygramApp::new();
        set_path_for_tests(&mut app, directory.join("polygram.workspace.json"));
        app.engine = Engine::new();
        app.engine
            .apply_batch(
                Scope::Root,
                vec![
                    Command::AddObject {
                        id: Some("001".to_owned()),
                        name: "YouTube".to_owned(),
                        kind: NodeKind::Process,
                        author: None,
                        at: Some([100, 80]),
                        parent: None,
                        direction: None,
                        icon: None,
                        description: None,
                    },
                    Command::AddMetricDef {
                        id: Some("views".to_owned()),
                        name: "Просмотры".to_owned(),
                        kind: MetricKind::Number,
                        unit: String::new(),
                        api: None,
                    },
                    Command::AddMetricEntry {
                        object: "001".to_owned(),
                        dir: Direction::Result,
                        id: Some("views".to_owned()),
                        metric_def: "views".to_owned(),
                        name: "Просмотры".to_owned(),
                        value: MetricValue::Number(1.0),
                        required: MetricValue::Null,
                        max: None,
                        fact: MetricValue::Null,
                    },
                ],
            )
            .unwrap();
        app.sync_canvas_from_engine();
        let target = MetricTarget {
            object_id: "001".to_owned(),
            direction: Direction::Result,
            entry_id: "views".to_owned(),
        };
        let published = app.published().clone();
        app.right_click_metric = Some(target.clone());
        app.right_click = Some(egui::pos2(120.0, 100.0));
        app.menu_just_opened = true;
        let context = egui::Context::default();
        let mut raw_input = egui::RawInput::default();
        raw_input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        ));
        let mut output = context.run_ui(raw_input.clone(), |ctx| {
            render_menu(&mut app, ctx, &published);
        });
        output.textures_delta.clear();
        assert!(context.memory(|memory| {
            memory
                .area_rect(egui::Id::new("metric_context_menu"))
                .is_some()
        }));

        open_editor(&mut app, &published, &target);
        let mut output = context.run_ui(raw_input.clone(), |ctx| {
            render_editor(&mut app, ctx);
        });
        output.textures_delta.clear();
        let editor_rect = context
            .memory(|memory| memory.area_rect(egui::Id::new("metric_context_editor")))
            .expect("editor rect");
        assert!((editor_rect.width() - 540.0).abs() < 0.1);

        app.dialogs.add_metric_target = Some(("001".to_owned(), Direction::Result));
        app.dialogs.add_metric_process_name = "YouTube".to_owned();
        let mut output = context.run_ui(raw_input, |ctx| {
            super::super::add_metric::handle_add_metric_dialog(&mut app, ctx, &published);
        });
        output.textures_delta.clear();
        let add_rect = context
            .memory(|memory| memory.area_rect(egui::Id::new("add_metric_dialog")))
            .expect("add dialog rect");
        assert_eq!(editor_rect.size(), add_rect.size());
        app.dialogs.reset_add_metric();

        let mut dialog = app.dialogs.metric_edit.clone().unwrap();
        assert_eq!(dialog.name, "Просмотры");
        let binding = editor_binding(&target);
        assert_eq!(binding.object, "001");
        assert_eq!(binding.entry, "views");
        dialog.name = "Просмотры видео".to_owned();
        dialog.description = "Количество просмотров опубликованного видео".to_owned();
        dialog.unit = "просмотров".to_owned();
        apply_editor(&mut app, &dialog).unwrap();
        let object = app
            .canvas
            .objects
            .iter()
            .find(|object| object.id == "001")
            .unwrap();
        assert_eq!(object.results[0].value, MetricValue::Number(1.0));
        dialog.value = "42".to_owned();
        apply_editor(&mut app, &dialog).unwrap();
        let object = app
            .canvas
            .objects
            .iter()
            .find(|object| object.id == "001")
            .unwrap();
        assert_eq!(object.results[0].name, "views");
        assert_eq!(object.results[0].title, "Просмотры видео");
        assert_eq!(object.results[0].value, MetricValue::Number(42.0));
        assert_eq!(
            object.results[0].description,
            "Количество просмотров опубликованного видео"
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

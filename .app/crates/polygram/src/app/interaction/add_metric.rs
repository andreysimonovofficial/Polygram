//! Модальное окно добавления Показателя в фирменном оформлении Polygram.
//! Горизонтальные поля вынесены в `fields` и используются также окном изменения.

use crate::app::log::LogCategory;
use crate::app::PolygramApp;
use egui::{Context, Window};
use polygram_canvas::modal::{footer, header, modal_frame, paint_overlay};
use polygram_core::{runtime::Published, Direction, MetricValue};

pub mod date_popup;
pub mod fields;
pub mod type_icon;

pub use date_popup::render_date_time_popup;
pub use type_icon::{is_date_kind, metric_kind_icon, metric_kind_next, parse_metric_value};

/// Модальное диалоговое окно добавления показателя.
pub fn handle_add_metric_dialog(app: &mut PolygramApp, ctx: &Context, published: &Published) {
    let Some((object_id, dir)) = &app.dialogs.add_metric_target.clone() else {
        return;
    };
    let object_id = object_id.clone();
    let dir = *dir;

    let container_type = match dir {
        Direction::Request => "ЗАПРОС",
        Direction::Result => "РЕЗУЛЬТАТ",
    };
    let label = format!("Добавить Показатель в {container_type}");
    let mut done = false;
    let mut cancelled = false;

    let existing_md = published
        .metric_defs
        .iter()
        .find(|definition| definition.name == app.dialogs.add_metric_name.trim())
        .cloned();

    paint_overlay(ctx);
    let window_height = 269.0;
    let screen_rect = ctx.viewport_rect();
    let center_pos = egui::pos2(
        screen_rect.center().x - 270.0,
        screen_rect.center().y - window_height / 2.0,
    );

    Window::new("add_metric_dialog")
        .id(egui::Id::new("add_metric_dialog"))
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .fixed_size([540.0, window_height])
        .fixed_pos(center_pos)
        .frame(modal_frame())
        .show(ctx, |ui| {
            if header(ui, &app.dialogs.add_metric_process_name, &label, None) {
                cancelled = true;
            }

            let dialogs = &mut app.dialogs;
            let sources = &mut app.sources;
            fields::render_metric_form(
                ui,
                ctx,
                fields::MetricForm {
                    kind: &mut dialogs.add_metric_kind,
                    name: &mut dialogs.add_metric_name,
                    description: &mut dialogs.add_metric_description,
                    value: &mut dialogs.add_metric_value,
                    unit: &mut dialogs.add_metric_unit,
                    date: &mut dialogs.add_metric_date,
                    date_popup_open: &mut dialogs.add_metric_date_popup_open,
                    time: &mut dialogs.add_metric_time,
                },
                true,
                || sources.open(),
            );

            ui.add_space(12.0);
            if footer(ui) {
                done = true;
            }
        });

    if cancelled {
        app.log_event(
            LogCategory::Ui,
            "modal_close",
            Some(&object_id),
            format!(
                "Диалог добавления показателя отменён для объекта {}",
                object_id
            ),
            None,
            None,
            true,
        );
        app.dialogs.reset_add_metric();
        return;
    }

    if done {
        let name = app.dialogs.add_metric_name.trim().to_owned();
        if name.is_empty() {
            app.dialogs.reset_add_metric();
            return;
        }

        let value = parse_metric_value(&app.dialogs.add_metric_value, app.dialogs.add_metric_kind);
        let object_id_for_cmd = object_id.clone();
        let name_for_cmd = name.clone();
        let kind = app.dialogs.add_metric_kind;
        let unit = app.dialogs.add_metric_unit.trim().to_owned();
        let unit_for_log = unit.clone();
        let (entry_value, entry_required) = match dir {
            Direction::Request => (MetricValue::Null, value.clone()),
            Direction::Result => (value.clone(), MetricValue::Null),
        };
        let reuse_existing = existing_md
            .as_ref()
            .map(|definition| kind == definition.kind)
            .unwrap_or(false);

        let mut commands = Vec::new();
        if !reuse_existing {
            commands.push(polygram_core::Command::AddMetricDef {
                id: Some(name_for_cmd.clone()),
                name: name_for_cmd.clone(),
                kind,
                unit,
                api: None,
            });
        }
        commands.push(polygram_core::Command::AddMetricEntry {
            object: object_id_for_cmd.clone(),
            dir,
            id: Some(name_for_cmd.clone()),
            metric_def: if reuse_existing {
                existing_md.as_ref().unwrap().name.clone()
            } else {
                name_for_cmd.clone()
            },
            name: name_for_cmd.clone(),
            value: entry_value,
            required: entry_required,
            max: None,
            fact: MetricValue::Null,
        });
        commands.push(polygram_core::Command::SetEntryDescription {
            object: object_id_for_cmd,
            entry: name_for_cmd,
            direction: dir,
            description: app.dialogs.add_metric_description.trim().to_owned(),
        });
        app.apply_batch(commands);

        app.log_event(
            LogCategory::State,
            "create_object",
            Some(&object_id),
            format!(
                "Создан Показатель «{}» ({:?}, значение: {}, ед.: {}) для объекта {}",
                name, kind, app.dialogs.add_metric_value, unit_for_log, object_id
            ),
            None,
            None,
            true,
        );
        app.dialogs.reset_add_metric();
    }
}

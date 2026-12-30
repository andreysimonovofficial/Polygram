//! Окно показателя: одно для нового показателя и для изменения существующего.

use crate::app::controls;
use egui::{Align, Context, Layout, Margin, Window};
use egui_lucide::Lucide;
use polygram_canvas::modal::{modal_frame, paint_overlay};
use polygram_core::{Command, Direction, MetricKind, MetricValue, Scope};

use crate::app::dialogs::MetricTarget;
use crate::app::log::LogCategory;
use crate::app::sidebar::style;
use crate::app::sources::model::MetricBinding;
use crate::app::{persistence, PolygramApp};

mod draft;
pub mod kinds;
pub(crate) mod kit;
pub(crate) mod moment;
pub mod value_row;

pub use draft::{Draft, From};
pub use kinds::{is_date_kind, metric_kind_icon, parse_metric_value};

const WINDOW: &str = "metric_window";
const WIDTH: f32 = 560.0;

#[derive(Clone, Debug)]
pub struct MetricDialog {
    pub object_id: String,
    pub direction: Direction,
    /// Пусто — показатель ещё не создан.
    pub entry_id: Option<String>,
    pub draft: Draft,
    pub error: Option<String>,
}

impl PolygramApp {
    pub(crate) fn open_new_metric(&mut self, object_id: &str, direction: Direction) {
        let draft = Draft::new(MetricKind::Number);
        self.dialogs.metric = Some(MetricDialog {
            object_id: object_id.to_owned(),
            direction,
            entry_id: None,
            draft,
            error: None,
        });
    }

    pub(crate) fn open_metric(&mut self, target: &MetricTarget) {
        let Ok((_, entry)) = self.engine.find_entry_in_direction(
            &target.object_id,
            &target.entry_id,
            target.direction,
        ) else {
            return;
        };
        let hierarchy = self.engine.hierarchy();
        let meta = hierarchy.object_metric(entry);
        let definition = hierarchy.metric_def(meta.metric_def);
        let value = match target.direction {
            Direction::Request => &self.engine.values().required[entry.idx()],
            Direction::Result => &self.engine.values().value[entry.idx()],
        };
        let mut draft = Draft::of(definition.kind, value, definition.unit.clone());
        draft.name = self
            .canvas
            .objects
            .iter()
            .filter(|object| object.id == target.object_id)
            .flat_map(|object| {
                if target.direction == Direction::Request {
                    &object.requests
                } else {
                    &object.results
                }
            })
            .find(|metric| metric.name == target.entry_id)
            .map_or_else(|| definition.name.clone(), |metric| metric.title.clone());
        draft.description = meta.description.clone();
        draft.formula = self.engine.show_formula(&target.object_id, &meta.formula);
        draft.from = match (
            meta.formula.is_empty(),
            value.is_null() && target.direction == Direction::Result,
        ) {
            (false, _) => From::Formula,
            (true, true) => From::Agent,
            (true, false) => From::Me,
        };
        self.dialogs.metric = Some(MetricDialog {
            object_id: target.object_id.clone(),
            direction: target.direction,
            entry_id: Some(target.entry_id.clone()),
            draft: draft.keep_original(value.clone()),
            error: None,
        });
    }

    /// Сервис, который сейчас присылает значение показателя.
    fn service_of(&self, object: &str, entry: &str) -> Option<String> {
        self.sources
            .registry()
            .sources()
            .iter()
            .filter(|source| !source.deleted)
            .find(|source| {
                let bound =
                    |binding: &MetricBinding| binding.object == object && binding.entry == entry;
                source
                    .metrics
                    .iter()
                    .any(|metric| metric.bindings.iter().any(bound))
            })
            .map(|source| source.name.clone())
    }

    /// Сохраняет окно; возвращает ID записи.
    pub(crate) fn save_metric(&mut self, dialog: &MetricDialog) -> Result<String, String> {
        let draft = &dialog.draft;
        let (object, name) = (&dialog.object_id, draft.name.trim().to_owned());
        if name.is_empty() {
            return Err("Введите название показателя".to_owned());
        }
        let counts = draft.from == From::Formula && polygram_core::formula::number_kind(draft.kind);
        let formula = if counts {
            self.engine.read_formula(object, &draft.formula)?
        } else {
            String::new()
        };
        // Значение посчитает формула или запишет агент: прежнее число остаётся до первого нового.
        let typed = dialog.direction == Direction::Request || draft.from == From::Me;
        let value = if typed { Some(draft.value()?) } else { None };
        let unit = if draft.kind == MetricKind::Number {
            draft.unit.trim().to_owned()
        } else {
            String::new()
        };
        let mut commands = Vec::new();
        let entry = match &dialog.entry_id {
            Some(entry) => {
                let (_, ix) = self
                    .engine
                    .find_entry_in_direction(object, entry, dialog.direction)
                    .map_err(|error| error.to_string())?;
                let definition = self
                    .engine
                    .hierarchy()
                    .metric_def(self.engine.hierarchy().object_metric(ix).metric_def);
                commands.push(Command::RenameMetricEntry {
                    object: object.clone(),
                    entry: entry.clone(),
                    name,
                });
                if definition.kind != draft.kind {
                    commands.push(Command::SetMetricDefKind {
                        metric_def: definition.ext_id.clone(),
                        kind: draft.kind,
                    });
                }
                if definition.unit != unit {
                    commands.push(Command::SetMetricDefUnit {
                        metric_def: definition.ext_id.clone(),
                        unit,
                    });
                }
                entry.clone()
            }
            None => {
                if self
                    .engine
                    .find_entry_in_direction(object, &name, dialog.direction)
                    .is_ok()
                {
                    return Err("Показатель с таким названием здесь уже есть".to_owned());
                }
                let same = self
                    .published()
                    .metric_defs
                    .iter()
                    .find(|definition| {
                        definition.name == name
                            && definition.kind == draft.kind
                            && definition.unit == unit
                    })
                    .map(|definition| definition.id.clone());
                let definition = match same {
                    Some(id) => id,
                    None => {
                        let id = if self.engine.find_metric_def(&name).is_ok() {
                            crate::app::id::unique_id("metric")
                        } else {
                            name.clone()
                        };
                        commands.push(Command::AddMetricDef {
                            id: Some(id.clone()),
                            name: name.clone(),
                            kind: draft.kind,
                            unit,
                            api: None,
                        });
                        id
                    }
                };
                commands.push(Command::AddMetricEntry {
                    object: object.clone(),
                    dir: dialog.direction,
                    id: Some(name.clone()),
                    metric_def: definition,
                    name: name.clone(),
                    value: MetricValue::Null,
                    required: MetricValue::Null,
                    max: None,
                    fact: MetricValue::Null,
                });
                name
            }
        };
        let had = self
            .engine
            .find_entry_in_direction(object, &entry, dialog.direction)
            .is_ok_and(|(_, ix)| !self.engine.hierarchy().object_metric(ix).formula.is_empty());
        if dialog.direction == Direction::Result || counts || had {
            commands.push(Command::SetFormula {
                object: object.clone(),
                entry: entry.clone(),
                formula,
                direction: dialog.direction,
            });
        }
        let leaves = dialog.direction == Direction::Request && draft.leaves_service;
        if leaves {
            commands.push(Command::SetSupplied {
                object: object.clone(),
                entry: entry.clone(),
                value: MetricValue::Null,
            });
        }
        if let Some(value) = value {
            commands.push(match dialog.direction {
                Direction::Request => Command::SetRequired {
                    object: object.clone(),
                    entry: entry.clone(),
                    required: value,
                },
                Direction::Result => Command::SetValue {
                    object: object.clone(),
                    entry: entry.clone(),
                    value,
                },
            });
        }
        commands.push(Command::SetEntryDescription {
            object: object.clone(),
            entry: entry.clone(),
            direction: dialog.direction,
            description: draft.description.trim().to_owned(),
        });
        let objects = self.engine.geometry().objects;
        let before = objects
            .iter()
            .find(|node| node.id == *object)
            .and_then(|node| {
                let entries = if dialog.direction == Direction::Request {
                    &node.requests
                } else {
                    &node.results
                };
                entries
                    .iter()
                    .find(|metric| metric.name == entry)
                    .map(|metric| metric.description.clone())
            });
        let result = self.engine.apply_batch(Scope::Root, commands);
        if result.is_ok() {
            self.person_described(&before.unwrap_or_default(), &draft.description);
        }
        self.sync_canvas_from_engine();
        if leaves && result.is_ok() {
            self.sources.unbind(&MetricBinding {
                object: object.clone(),
                entry: entry.clone(),
            });
        }
        persistence::save_now_result(self)?;
        result.map_err(|(_, error)| format!("Не получилось сохранить: {error}"))?;
        self.log_event(
            LogCategory::State,
            "save_metric",
            Some(object),
            format!("Показатель «{entry}» сохранён"),
            None,
            None,
            true,
        );
        Ok(entry)
    }
}

pub fn render(app: &mut PolygramApp, ctx: &Context) {
    let Some(mut dialog) = app.dialogs.metric.take() else {
        return;
    };
    let owner = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == dialog.object_id)
        .map(|object| object.name.clone());
    // Процесс могли удалить с другого устройства, пока окно открыто.
    let Some(owner) = owner else { return };
    let service = dialog
        .entry_id
        .as_ref()
        .and_then(|entry| app.service_of(&dialog.object_id, entry));
    let linked = dialog.entry_id.as_ref().is_some_and(|entry| {
        let found =
            app.engine
                .find_entry_in_direction(&dialog.object_id, entry, Direction::Request);
        dialog.direction == Direction::Request
            && found.is_ok_and(|(_, ix)| app.engine.hierarchy().in_entries(ix).next().is_some())
    });
    let side = if dialog.direction == Direction::Request {
        "Запрос"
    } else {
        "Результат"
    };
    let (mut close, mut save, mut open_service) = (false, false, false);
    let typing = ctx.text_edit_focused();

    paint_overlay(ctx);
    let screen = ctx.viewport_rect();
    let width = WIDTH.min(screen.width() - 24.0);
    Window::new(WINDOW)
        .id(egui::Id::new(WINDOW))
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .fixed_size([width, 0.0])
        .frame(modal_frame().inner_margin(Margin::same(24)))
        .show(ctx, |ui| {
            ui.set_width(width - 48.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal(|ui| {
                let code = dialog
                    .entry_id
                    .as_ref()
                    .and_then(|entry| app.metric_code(&dialog.object_id, entry));
                let code = code.map(|code| format!(" · ID {code}")).unwrap_or_default();
                kit::note(ui, format!("{side} процесса «{owner}»{code}"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = controls::icon(ui, Lucide::X, "Закрыть").clicked()
                });
            });
            let name = ui.add(
                controls::field(&mut dialog.draft.name)
                    .font(style::semibold(16.0))
                    .hint_text("Название показателя"),
            );
            if dialog.entry_id.is_none()
                && dialog.draft.name.is_empty()
                && ctx.memory(|memory| memory.focused().is_none())
            {
                name.request_focus();
            }
            let room = (screen.height() - 230.0).max(160.0);
            egui::ScrollArea::vertical()
                .max_height(room)
                .min_scrolled_height(room)
                .show(ui, |ui| {
                    ui.set_width(width - 48.0);
                    dialog.draft.kinds_ui(ui, dialog.direction);
                    open_service =
                        dialog
                            .draft
                            .from_ui(ui, dialog.direction, service.as_deref(), linked);
                    ui.add_space(4.0);
                    dialog.draft.value_ui(
                        ui,
                        dialog.direction,
                        &dialog.object_id,
                        &app.engine,
                        service.is_some(),
                    );
                    description_ui(ui, &mut dialog.draft.description);
                });
            if let Some(error) = &dialog.error {
                ui.label(
                    egui::RichText::new(error)
                        .font(style::regular(14.0))
                        .color(style::LIVE_RED),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                save = controls::main(ui, "Сохранить").clicked();
                close |= controls::plain(ui, "Отмена").clicked();
            });
        });
    save |= ctx.input(|input| {
        input.key_pressed(egui::Key::Enter)
            && (input.modifiers.command || typing && !input.modifiers.shift)
    }) && dialog.draft.kind != MetricKind::Text;
    if close || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        return;
    }
    if !save && !open_service {
        app.dialogs.metric = Some(dialog);
        return;
    }
    match app.save_metric(&dialog) {
        Ok(entry) if open_service => app.sources.open_for_binding(MetricBinding {
            object: dialog.object_id,
            entry,
        }),
        Ok(_) => {}
        Err(error) => {
            dialog.error = Some(error);
            app.dialogs.metric = Some(dialog);
        }
    }
}

/// Как выглядит готово. Файл и папка встают в текст строкой пути, ссылку вставляют сами.
fn description_ui(ui: &mut egui::Ui, text: &mut String) {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.label(kit::title("Описание"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            controls::attach_menu(ui, "Добавить файл или папку", |ui| {
                ui.set_width(200.0);
                if controls::menu_item(ui, Some(Lucide::File), "Файл", false) {
                    picked = rfd::FileDialog::new()
                        .set_title("Пример или материал для агента")
                        .pick_file();
                }
                if controls::menu_item(ui, Some(Lucide::FolderTree), "Папка", false) {
                    picked = rfd::FileDialog::new()
                        .set_title("Папка для агента")
                        .pick_folder();
                }
            });
        });
    });
    if let Some(path) = picked {
        crate::app::description::add_line(text, &path.to_string_lossy());
    }
    ui.add(
        controls::area(text)
            .desired_rows(3)
            .hint_text("Как выглядит готово. Можно вставить ссылку или путь к примеру"),
    );
}

#[cfg(test)]
mod tests;

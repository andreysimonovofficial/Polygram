//! Единый контур рискованных действий пользователя и агента.
//!
//! Команда создаёт запрос подтверждения, модальное окно исполняет его, а агент
//! получает фактический результат или отмену через локальный RPC.

use std::collections::{HashMap, HashSet, VecDeque};

use polygram_core::{Command, NodeKind, Scope};
use serde_json::{json, Value as JsonValue};

use super::{design, persistence, PolygramApp};
use crate::app::id::unique_id;

/// Подтверждаемое изменение с уже разрешёнными идентификаторами и понятными подписями.
#[derive(Clone, Debug)]
pub enum ConfirmationAction {
    DeleteObjects {
        object_ids: Vec<String>,
        labels: Vec<String>,
    },
    DeleteMetric {
        object_id: String,
        entry_id: String,
        object_name: String,
        entry_name: String,
    },
    DeleteSource {
        source_id: String,
        source_name: String,
    },
}

#[derive(Clone, Debug)]
struct PendingConfirmation {
    id: String,
    action: ConfirmationAction,
}

#[derive(Clone, Debug)]
struct PendingSecret {
    id: String,
    target_id: String,
    secret_ref: String,
}

/// Активное модальное подтверждение и небольшая очередь результатов для агента.
#[derive(Default)]
pub struct ActionState {
    pending: Option<PendingConfirmation>,
    pending_secret: Option<PendingSecret>,
    /// Номер связи устройств, которую подтверждают в своём окне.
    pending_link: Option<String>,
    completed: HashMap<String, JsonValue>,
    completion_order: VecDeque<String>,
}

impl ActionState {
    /// Поставить рискованное действие в очередь, не выполняя его немедленно.
    pub fn request(&mut self, action: ConfirmationAction) -> Result<JsonValue, String> {
        if self.waiting() {
            return Err("Дождитесь решения по текущему окну подтверждения".to_owned());
        }
        let id = unique_id("confirmation");
        let message = confirmation_message(&action);
        self.pending = Some(PendingConfirmation {
            id: id.clone(),
            action,
        });
        Ok(json!({
            "confirmation_required": true,
            "action_id": id,
            "status": "pending",
            "message": message,
        }))
    }

    /// Человек ещё не ответил на окно подтверждения.
    pub fn waiting(&self) -> bool {
        self.pending.is_some() || self.pending_secret.is_some() || self.pending_link.is_some()
    }

    /// Занимает очередь под окно «Связать устройства?» и возвращает номер действия.
    pub fn begin_link(&mut self) -> Result<String, String> {
        if self.waiting() {
            return Err("Дождитесь решения по текущему окну подтверждения".to_owned());
        }
        let id = unique_id("device-link");
        self.pending_link = Some(id.clone());
        Ok(id)
    }

    pub fn finish_link(&mut self, id: &str, result: JsonValue) {
        if self.pending_link.as_deref() == Some(id) {
            self.pending_link = None;
            self.complete(id.to_owned(), result);
        }
    }

    pub fn request_secret(
        &mut self,
        target_id: &str,
        secret_ref: &str,
    ) -> Result<JsonValue, String> {
        if self.waiting() {
            return Err("Сначала завершите текущее действие Поли.".to_owned());
        }
        let id = unique_id("secret-entry");
        self.pending_secret = Some(PendingSecret {
            id: id.clone(),
            target_id: target_id.to_owned(),
            secret_ref: secret_ref.to_owned(),
        });
        Ok(json!({
            "confirmation_required": true,
            "action_id": id,
            "secret_ref": secret_ref,
            "status": "pending",
            "message": "Введите секрет в защищённом поле Polygram; он не попадёт в чат.",
        }))
    }

    pub fn complete_secret(&mut self, target_id: &str, secret_ref: &str) -> Result<(), String> {
        let Some(pending) = self
            .pending_secret
            .as_ref()
            .filter(|pending| pending.target_id == target_id && pending.secret_ref == secret_ref)
            .cloned()
        else {
            return Ok(());
        };
        self.pending_secret = None;
        self.complete(
            pending.id,
            json!({
                "status": "completed",
                "saved": true,
                "secret_ref": pending.secret_ref,
            }),
        );
        Ok(())
    }

    pub fn cancel_secret_request(&mut self, action_id: &str) {
        if self
            .pending_secret
            .as_ref()
            .is_some_and(|pending| pending.id == action_id)
        {
            self.pending_secret = None;
        }
    }

    fn complete(&mut self, id: String, mut result: JsonValue) {
        if let Some(object) = result.as_object_mut() {
            object.insert("action_id".to_owned(), json!(id.clone()));
        }
        self.completion_order.push_back(id.clone());
        self.completed.insert(id, result);
        while self.completion_order.len() > 32 {
            if let Some(oldest) = self.completion_order.pop_front() {
                self.completed.remove(&oldest);
            }
        }
    }

    /// Прочитать ожидание или фактический исход для локального посредника.
    pub fn result(&self, action_id: &str) -> Result<JsonValue, String> {
        if self.pending_link.as_deref() == Some(action_id) {
            return Ok(json!({ "action_id": action_id, "status": "pending" }));
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.id == action_id)
        {
            return Ok(json!({ "action_id": action_id, "status": "pending" }));
        }
        if self
            .pending_secret
            .as_ref()
            .is_some_and(|pending| pending.id == action_id)
        {
            return Ok(json!({ "action_id": action_id, "status": "pending" }));
        }
        self.completed
            .get(action_id)
            .cloned()
            .ok_or_else(|| format!("Confirmation not found: {action_id}"))
    }
}

/// Сформировать запрос на удаление объектов с человекочитаемым списком.
pub fn delete_objects_request(
    app: &mut PolygramApp,
    object_ids: Vec<String>,
) -> Result<JsonValue, String> {
    let mut unique = Vec::new();
    for object_id in object_ids {
        if !unique.contains(&object_id) {
            unique.push(object_id);
        }
    }
    if unique.is_empty() {
        return Err("Укажите хотя бы один объект для удаления".to_owned());
    }
    let mut labels = Vec::new();
    for object_id in &unique {
        let object = app
            .canvas
            .objects
            .iter()
            .find(|object| object.id == *object_id)
            .ok_or_else(|| format!("Object not found: {object_id}"))?;
        let kind = match object.kind {
            NodeKind::Department => "Отдел",
            NodeKind::Process => "Процесс",
            _ => "Объект",
        };
        labels.push(format!("{kind} «{}» #{}", object.name, object.id));
    }
    app.actions.request(ConfirmationAction::DeleteObjects {
        object_ids: unique,
        labels,
    })
}

/// Сформировать запрос на удаление конкретной записи Процесса.
pub fn delete_metric_request(
    app: &mut PolygramApp,
    object_id: &str,
    entry_id: &str,
) -> Result<JsonValue, String> {
    let object = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == object_id)
        .ok_or_else(|| format!("Object not found: {object_id}"))?;
    let entry = object
        .requests
        .iter()
        .chain(object.results.iter())
        .find(|entry| entry.name == entry_id)
        .ok_or_else(|| format!("Entry not found: {entry_id}"))?;
    app.actions.request(ConfirmationAction::DeleteMetric {
        object_id: object_id.to_owned(),
        entry_id: entry_id.to_owned(),
        object_name: object.name.clone(),
        entry_name: entry.title.clone(),
    })
}

/// Сформировать запрос на мягкое удаление источника.
pub fn delete_source_request(app: &mut PolygramApp, source_id: &str) -> Result<JsonValue, String> {
    let source = app
        .sources
        .registry()
        .get(source_id)
        .ok_or_else(|| format!("Source not found: {source_id}"))?;
    app.actions.request(ConfirmationAction::DeleteSource {
        source_id: source_id.to_owned(),
        source_name: source.name.clone(),
    })
}

/// Нарисовать активное модальное окно и исполнить выбор пользователя один раз.
pub fn render_confirmation(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(pending) = app.actions.pending.clone() else {
        return;
    };
    let mut choice = None;
    egui::Modal::new(egui::Id::new("polygram_action_confirmation"))
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .frame(design::window_frame(&app.canvas.theme))
        .show(ctx, |ui| {
            ui.set_width(460.0);
            let theme = &app.canvas.theme;
            egui::Frame::new()
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    design::window_title(ui, theme, confirmation_title(&pending.action));
                    ui.add_space(12.0);
                    design::label(ui, theme, confirmation_message(&pending.action));
                    ui.add_space(8.0);
                    design::muted(
                        ui,
                        theme,
                        "Это действие нельзя отменить через журнал версий.",
                    );
                    ui.add_space(18.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if design::primary_button(ui, theme, "Удалить").clicked() {
                            choice = Some(true);
                        }
                        if design::secondary_button(ui, theme, "Отмена").clicked() {
                            choice = Some(false);
                        }
                    });
                });
        });
    if let Some(confirmed) = choice {
        resolve_confirmation(app, confirmed);
    }
}

fn resolve_confirmation(app: &mut PolygramApp, confirmed: bool) {
    let Some(pending) = app.actions.pending.take() else {
        return;
    };
    let mut result = if confirmed {
        execute_confirmed(app, &pending.action).unwrap_or_else(
            |error| json!({ "action_id": pending.id.clone(), "status": "error", "error": error }),
        )
    } else {
        json!({
            "action_id": pending.id.clone(),
            "status": "cancelled",
            "cancelled": true,
            "message": "Пользователь отклонил действие; ничего не изменено",
        })
    };
    app.actions.complete(pending.id, result);
}

fn execute_confirmed(
    app: &mut PolygramApp,
    action: &ConfirmationAction,
) -> Result<JsonValue, String> {
    match action {
        ConfirmationAction::DeleteObjects { object_ids, labels } => {
            let roots = deletion_roots(app, object_ids);
            let commands = roots
                .iter()
                .map(|object| Command::RemoveObject {
                    object: object.clone(),
                })
                .collect::<Vec<_>>();
            if let Err((index, error)) = app.engine.apply_batch(Scope::Root, commands) {
                app.sync_canvas_from_engine();
                persistence::save_now_result(app)?;
                return Err(format!(
                    "Delete command {} failed; earlier commands remain saved: {error}",
                    index + 1
                ));
            }
            app.selected_objects
                .retain(|selected| !object_ids.contains(selected));
            app.sync_canvas_from_engine();
            persistence::save_now_result(app)?;
            Ok(json!({
                "status": "completed",
                "deleted": true,
                "object_ids": object_ids,
                "objects": labels,
                "saved": true,
            }))
        }
        ConfirmationAction::DeleteMetric {
            object_id,
            entry_id,
            entry_name,
            ..
        } => {
            app.engine
                .apply(
                    Scope::Root,
                    Command::RemoveMetricEntry {
                        object: object_id.clone(),
                        entry: entry_id.clone(),
                    },
                )
                .map_err(|error| error.to_string())?;
            app.sync_canvas_from_engine();
            persistence::save_now_result(app)?;
            Ok(json!({
                "status": "completed",
                "deleted": true,
                "object_id": object_id,
                "entry_id": entry_id,
                "name": entry_name,
                "saved": true,
            }))
        }
        ConfirmationAction::DeleteSource {
            source_id,
            source_name,
        } => {
            app.sources.registry_mut().set_deleted(source_id, true);
            persistence::save_now_result(app)?;
            Ok(json!({
                "status": "completed",
                "deleted": true,
                "source_id": source_id,
                "name": source_name,
                "saved": true,
            }))
        }
    }
}

/// Если выбраны родитель и потомок, корневое удаление уже включает потомка.
fn deletion_roots(app: &PolygramApp, object_ids: &[String]) -> Vec<String> {
    let selected: HashSet<&str> = object_ids.iter().map(String::as_str).collect();
    object_ids
        .iter()
        .filter(|object_id| {
            let mut current = app
                .canvas
                .objects
                .iter()
                .find(|object| &object.id == *object_id)
                .and_then(|object| object.parent.clone());
            let mut has_selected_ancestor = false;
            while let Some(parent) = current {
                if selected.contains(parent.as_str()) {
                    has_selected_ancestor = true;
                    break;
                }
                current = app
                    .canvas
                    .objects
                    .iter()
                    .find(|object| object.id == parent)
                    .and_then(|object| object.parent.clone());
            }
            !has_selected_ancestor
        })
        .cloned()
        .collect()
}

/// Тестовый вход в тот же исход, который выбирает пользователь в модальном окне.
#[cfg(test)]
pub(crate) fn resolve_for_tests(app: &mut PolygramApp, confirmed: bool) {
    resolve_confirmation(app, confirmed);
}

fn confirmation_title(action: &ConfirmationAction) -> &'static str {
    match action {
        ConfirmationAction::DeleteObjects { object_ids, .. } if object_ids.len() > 1 => {
            "Удалить объекты"
        }
        ConfirmationAction::DeleteObjects { .. } => "Удалить объект",
        ConfirmationAction::DeleteMetric { .. } => "Удалить показатель",
        ConfirmationAction::DeleteSource { .. } => "Удалить источник",
    }
}

fn confirmation_message(action: &ConfirmationAction) -> String {
    match action {
        ConfirmationAction::DeleteObjects { labels, .. } if labels.len() > 1 => {
            format!("Удалить объекты: {}?", labels.join(", "))
        }
        ConfirmationAction::DeleteObjects { labels, .. } => {
            format!("Удалить {}?", labels.join(""))
        }
        ConfirmationAction::DeleteMetric {
            object_name,
            entry_name,
            ..
        } => format!("Удалить показатель «{entry_name}» из «{object_name}»? Его связи также будут удалены."),
        ConfirmationAction::DeleteSource { source_name, .. } => format!(
            "Удалить источник «{source_name}»? Привязки будут отключены, последние значения сохранятся."
        ),
    }
}

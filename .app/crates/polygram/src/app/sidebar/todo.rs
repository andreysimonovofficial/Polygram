//! To-Do пользователя, Поли, Отделов и Процессов: список задач прямо в Polygram.

use egui::{CornerRadius, CursorIcon, Key, Margin, Rect, RichText, Sense, TextEdit, Ui, Vec2};
use polygram_canvas::modal;
use serde::{Deserialize, Serialize};

use super::{
    model::{SidebarTarget, USER_ROOT_ID},
    state::SidebarState,
    style,
};
use crate::app::{id::unique_id, PolygramApp};

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct TodoItem {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub details: String,
    pub done: bool,
}

impl SidebarState {
    pub fn open_todo(&mut self, target_id: &str) {
        self.todo_target = Some(target_id.to_owned());
        self.todo_input.clear();
    }

    /// Новая задача либо обновление задачи с тем же названием.
    pub fn record_todo(
        &mut self,
        target_id: &str,
        title: &str,
        details: &str,
        append: bool,
        done: Option<bool>,
    ) {
        let items = self.todos.entry(target_id.to_owned()).or_default();
        self.last_todo_owner = target_id.to_owned();
        let same = |item: &TodoItem| item.title.trim().to_lowercase() == title.to_lowercase();
        // Открытая задача важнее давно выполненной с тем же названием.
        let known = items
            .iter()
            .position(|item| same(item) && !item.done)
            .or_else(|| {
                (append || done.is_some())
                    .then(|| items.iter().position(same))
                    .flatten()
            });
        let Some(index) = known else {
            items.push(TodoItem {
                id: unique_id("todo"),
                title: title.to_owned(),
                details: details.to_owned(),
                done: done.unwrap_or(false),
            });
            return;
        };
        let item = &mut items[index];
        if append && !item.details.is_empty() && !details.is_empty() {
            item.details = format!("{}\n{details}", item.details);
        } else if !details.is_empty() {
            item.details = details.to_owned();
        }
        if let Some(done) = done {
            item.done = done;
        }
    }

    pub fn open_todo_lines(&self, target_id: &str) -> Vec<String> {
        self.open_todos(target_id)
            .map(|item| {
                let details = item.details.replace('\n', "; ");
                if details.is_empty() {
                    item.title.clone()
                } else {
                    format!("{}: {details}", item.title)
                }
            })
            .collect()
    }

    fn open_todos(&self, target_id: &str) -> impl Iterator<Item = &TodoItem> {
        self.todos
            .get(target_id)
            .into_iter()
            .flatten()
            .filter(|item| !item.done)
    }
}

/// Кнопка в шапке чата; рядом с открытыми задачами видно их число в подсказке.
pub(super) fn render_button(ui: &mut Ui, state: &mut SidebarState, rect: Rect, target_id: &str) {
    let open = state.open_todos(target_id).count();
    let response = ui.interact(rect, ui.scope_id().with("todo_button"), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), style::HOVER_BG);
    }
    let color = if response.hovered() || open > 0 {
        style::TEXT
    } else {
        style::TEXT_DIM
    };
    style::paint_icon(
        ui,
        Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
        "list-todo",
        color,
    );
    let hint = if open == 0 {
        "To-Do".to_owned()
    } else {
        format!("To-Do: открытых задач {open}")
    };
    if response
        .on_hover_text(hint)
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
    {
        state.open_todo(target_id);
    }
}

/// Поле новой задачи, затем открытые задачи, под ними выполненные.
pub(super) fn render_list(ui: &mut Ui, state: &mut SidebarState, target_id: &str) {
    let input = ui.add(
        TextEdit::singleline(&mut state.todo_input)
            .hint_text("Новая задача, затем Enter")
            .margin(Margin::symmetric(10, 7))
            .desired_width(f32::INFINITY),
    );
    if input.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
        let title = std::mem::take(&mut state.todo_input);
        if !title.trim().is_empty() {
            state.record_todo(target_id, title.trim(), "", false, None);
        }
        input.request_focus();
    }
    ui.add_space(8.0);

    let Some(items) = state.todos.get_mut(target_id) else {
        return;
    };
    let mut removed = None;
    for done in [false, true] {
        if done && items.iter().any(|item| item.done) {
            ui.add_space(8.0);
            ui.label(
                RichText::new("ВЫПОЛНЕНО")
                    .font(style::semibold(11.0))
                    .color(style::TEXT_DIM),
            );
        }
        for item in items.iter_mut().filter(|item| item.done == done) {
            ui.push_id(item.id.clone(), |ui| {
                if render_item(ui, item) {
                    removed = Some(item.id.clone());
                }
            });
        }
    }
    if let Some(id) = removed {
        items.retain(|item| item.id != id);
    }
}

/// Возвращает `true`, если задачу удаляют.
fn render_item(ui: &mut Ui, item: &mut TodoItem) -> bool {
    let mut remove = false;
    ui.horizontal_top(|ui| {
        let was_done = item.done;
        ui.checkbox(&mut item.done, "");
        let width = (ui.available_width() - 28.0).max(80.0);
        ui.vertical(|ui| {
            ui.set_width(width);
            let color = if was_done { style::TEXT_DIM } else { style::TEXT };
            // Название правится на месте, длинное переносится на новую строку.
            ui.add(
                TextEdit::multiline(&mut item.title)
                    .font(style::regular(13.0))
                    .text_color(color)
                    .frame(egui::Frame::NONE)
                    .margin(Margin::ZERO)
                    .desired_rows(1)
                    .return_key(None)
                    .desired_width(width),
            );
            if !item.details.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(&item.details)
                            .font(style::regular(11.5))
                            .color(style::TEXT_DIM),
                    )
                    .wrap(),
                );
            }
        });
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
        let color = if response.hovered() {
            style::TEXT
        } else {
            style::TEXT_DIM
        };
        style::paint_icon(
            ui,
            Rect::from_center_size(rect.center(), Vec2::splat(13.0)),
            "x",
            color,
        );
        remove = response
            .on_hover_text("Удалить задачу")
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked();
    });
    ui.add_space(4.0);
    remove
}

pub(super) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(target_id) = app.sidebar.todo_target.clone() else {
        return;
    };
    let name = if target_id == USER_ROOT_ID {
        SidebarTarget::user(&app.sidebar.user_name).name
    } else {
        SidebarTarget::resolve(&app.canvas.objects, Some(&target_id)).name
    };
    let mut close = ctx.input(|input| input.key_pressed(Key::Escape));
    egui::Modal::new(egui::Id::new("todo_window"))
        .backdrop_color(egui::Color32::from_black_alpha(modal::MODAL_OVERLAY_ALPHA))
        .frame(modal::modal_frame())
        .show(ctx, |ui| {
            ui.set_width(520.0);
            close |= modal::header(ui, "To-Do", &name, None);
            egui::Frame::new()
                .inner_margin(Margin::symmetric(20, 4))
                .show(ui, |ui| {
                    ui.set_width(480.0);
                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .show(ui, |ui| render_list(ui, &mut app.sidebar, &target_id));
                    ui.add_space(8.0);
                });
            close |= modal::footer(ui);
        });
    if close {
        app.sidebar.todo_target = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::mcp::commands::execute;
    use crate::app::sidebar::model::AGENT_ROOT_ID;
    use crate::app::test_support::{run_ui, test_app, viewport_input};
    use serde_json::json;

    #[test]
    fn poly_records_notes_into_my_todo_and_node_tasks_into_their_own() {
        let (mut app, directory) = test_app("todo_owner");
        app.apply_cmd(polygram_core::Command::AddObject {
            id: Some("205".to_owned()),
            name: "Склад".to_owned(),
            kind: polygram_core::NodeKind::Process,
            author: None,
            at: Some([10, 10]),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        });
        execute(&mut app, "fix_task", json!({"title": "Позвонить", "text": "завтра"})).unwrap();
        execute(
            &mut app,
            "fix_task",
            json!({"title": "позвонить", "text": "в 10:00", "append": true}),
        )
        .unwrap();
        execute(
            &mut app,
            "fix_task",
            json!({"title": "Пересчитать остатки", "object_id": "205"}),
        )
        .unwrap();
        assert!(execute(&mut app, "fix_task", json!({"title": "Нет", "object_id": "999"})).is_err());
        execute(
            &mut app,
            "fix_task",
            json!({"title": "Проверить карту", "object_id": AGENT_ROOT_ID}),
        )
        .unwrap();
        assert_eq!(app.sidebar.open_todo_lines(AGENT_ROOT_ID), ["Проверить карту"]);

        let mine = &app.sidebar.todos[USER_ROOT_ID];
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].details, "завтра\nв 10:00");
        assert_eq!(app.sidebar.open_todo_lines("205"), ["Пересчитать остатки"]);
        let target = SidebarTarget::resolve(&app.canvas.objects, Some("205"));
        let instruction = app.node_system_instruction(&target).unwrap();
        assert!(instruction.contains("Пересчитать остатки"));

        execute(
            &mut app,
            "fix_task",
            json!({"title": "Пересчитать остатки", "object_id": "205", "done": true}),
        )
        .unwrap();
        assert!(app.sidebar.open_todo_lines("205").is_empty());
        assert_eq!(app.sidebar.todos["205"].len(), 1);

        // Выполненная задача не мешает завести такую же заново.
        app.sidebar
            .record_todo("205", "Пересчитать остатки", "", false, None);
        assert_eq!(app.sidebar.todos["205"].len(), 2);

        let saved = app.sidebar.snapshot();
        let mut restored = SidebarState::default();
        restored.restore(saved);
        assert_eq!(restored.todos, app.sidebar.todos);
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove todo directory");
    }

    #[test]
    fn window_shows_tasks_of_the_opened_chat() {
        let (mut app, directory) = test_app("todo_window");
        app.sidebar.record_todo(USER_ROOT_ID, "Моя задача", "", false, None);
        app.sidebar.record_todo(AGENT_ROOT_ID, "Позвонить", "", false, None);
        app.sidebar.open_todo(AGENT_ROOT_ID);
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut shown = String::new();
        for _ in 0..3 {
            let input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            let output = run_ui(&context, input, |ctx| render(&mut app, ctx));
            shown = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(format!("{}\n", text.galley.text())),
                    _ => None,
                })
                .collect();
        }
        assert!(shown.contains("Позвонить") && shown.contains("Поли"), "{shown}");
        assert!(!shown.contains("Моя задача"), "{shown}");
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove todo directory");
    }
}

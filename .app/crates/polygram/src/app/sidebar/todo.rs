//! To-Do пользователя, Поли, Отделов и Процессов: список задач прямо в Polygram.

use egui::{
    CornerRadius, CursorIcon, Key, Margin, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui,
    Vec2,
};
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

/// Задача, которую перетаскивают.
#[derive(Clone)]
struct DraggedTodo(String);

/// Ставит задачу перед указанной; без неё задача становится последней.
fn move_todo(items: &mut Vec<TodoItem>, id: &str, before: Option<&str>) {
    if before == Some(id) {
        return;
    }
    let Some(from) = items.iter().position(|item| item.id == id) else {
        return;
    };
    let item = items.remove(from);
    let to = before
        .and_then(|before| items.iter().position(|item| item.id == before))
        .unwrap_or(items.len());
    items.insert(to, item);
}

impl SidebarState {
    pub fn open_todo(&mut self, target_id: &str) {
        // Набранное раньше осталось либо в открытом окне, либо в списке на странице «Я».
        let owner = self.todo_target.take().unwrap_or_else(|| USER_ROOT_ID.to_owned());
        self.add_typed_todo(&owner);
        self.todo_target = Some(target_id.to_owned());
        self.todo_query.clear();
    }

    /// Записывает набранную, но ещё не добавленную задачу.
    fn add_typed_todo(&mut self, target_id: &str) {
        let title = std::mem::take(&mut self.todo_input);
        if !title.trim().is_empty() {
            self.record_todo(target_id, title.trim(), "", false, None);
            // Новая задача должна быть видна сразу.
            self.todo_query.clear();
        }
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

/// Поля новой задачи и поиска, затем открытые задачи, под ними выполненные.
/// Прокручиваются только задачи.
pub(super) fn render_list(
    ui: &mut Ui,
    state: &mut SidebarState,
    target_id: &str,
    max_height: f32,
) {
    render_new_task(ui, state, target_id);
    ui.add_space(4.0);
    render_search(ui, state);
    ui.add_space(8.0);
    egui::ScrollArea::vertical()
        .id_salt(("todo_list", target_id))
        .max_height(max_height)
        .show(ui, |ui| render_items(ui, state, target_id));
}

fn render_new_task(ui: &mut Ui, state: &mut SidebarState, target_id: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let width = ui.available_width() - 40.0;
        let input = text_field(ui, &mut state.todo_input, "Новая задача", width, 10);
        let (rect, button) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
        let fill = if button.hovered() {
            style::HOVER_BG
        } else {
            style::INPUT_BG
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            fill,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        style::paint_icon(
            ui,
            Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
            "plus",
            style::TEXT,
        );
        let clicked = button
            .on_hover_text("Добавить задачу")
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked();
        let entered = input.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        if clicked || entered {
            state.add_typed_todo(target_id);
            input.request_focus();
        }
    });
}

fn render_search(ui: &mut Ui, state: &mut SidebarState) {
    let width = ui.available_width();
    let field = text_field(ui, &mut state.todo_query, "Найти задачу", width, 32);
    let icon = Rect::from_center_size(
        egui::pos2(field.rect.left() + 17.0, field.rect.center().y),
        Vec2::splat(14.0),
    );
    style::paint_icon(ui, icon, "search", style::TEXT_DIM);
}

/// Ищет в названии и описании без учёта регистра.
fn matches(item: &TodoItem, query: &str) -> bool {
    item.title.to_lowercase().contains(query) || item.details.to_lowercase().contains(query)
}

fn text_field(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    width: f32,
    left: i8,
) -> egui::Response {
    ui.add_sized(
        Vec2::new(width, 32.0),
        TextEdit::singleline(text)
            .hint_text(hint)
            .font(style::regular(13.0))
            .text_color(style::TEXT)
            .vertical_align(egui::Align::Center)
            .frame(
                egui::Frame::new()
                    .fill(style::INPUT_BG)
                    .stroke(Stroke::new(1.0, style::BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin {
                        left,
                        right: 10,
                        top: 7,
                        bottom: 7,
                    }),
            ),
    )
}

fn render_items(ui: &mut Ui, state: &mut SidebarState, target_id: &str) {
    let Some(items) = state.todos.get_mut(target_id) else {
        return;
    };
    let query = state.todo_query.trim().to_lowercase();
    // Задача, которую сейчас правят, не исчезает из найденного на середине слова.
    let edited = ui.scope_id().with("edited");
    let kept: Option<String> = ui.data(|data| data.get_temp(edited)).flatten();
    let mut editing_now: Option<String> = None;
    let visible: Vec<bool> = items
        .iter()
        .map(|item| matches(item, &query) || kept.as_ref() == Some(&item.id))
        .collect();
    if !items.is_empty() && !visible.contains(&true) {
        ui.label(
            RichText::new("Ничего не найдено")
                .font(style::regular(12.5))
                .color(style::TEXT_DIM),
        );
        return;
    }
    let mut removed = None;
    let mut moved = None;
    for done in [false, true] {
        let shown = |item: &TodoItem, visible: &bool| item.done == done && *visible;
        if done && items.iter().zip(&visible).any(|(item, visible)| shown(item, visible)) {
            ui.add_space(8.0);
            ui.label(
                RichText::new("ВЫПОЛНЕНО")
                    .font(style::semibold(11.0))
                    .color(style::TEXT_DIM),
            );
        }
        let mut rows: Vec<(String, Rect)> = Vec::new();
        for (item, visible) in items.iter_mut().zip(&visible) {
            if !shown(item, visible) {
                continue;
            }
            let row = ui.push_id(item.id.clone(), |ui| {
                // Порядок найденных задач не меняют: между ними есть скрытые.
                let (remove, editing) = render_item(ui, item, query.is_empty());
                if remove {
                    removed = Some(item.id.clone());
                }
                if editing {
                    editing_now = Some(item.id.clone());
                }
            });
            rows.push((item.id.clone(), row.response.rect));
        }
        if let Some((id, before)) = drop_place(ui, &rows) {
            moved = Some((id, before));
        }
    }
    if let Some((id, before)) = moved {
        move_todo(items, &id, before.as_deref());
    }
    ui.data_mut(|data| data.insert_temp(edited, editing_now));
    if let Some(id) = removed {
        items.retain(|item| item.id != id);
    }
}

/// Показывает линией место перетаскиваемой задачи среди `rows` и возвращает его, когда её отпустили.
fn drop_place(ui: &Ui, rows: &[(String, Rect)]) -> Option<(String, Option<String>)> {
    let dragged = egui::DragAndDrop::payload::<DraggedTodo>(ui.ctx())?;
    let pointer = ui.ctx().pointer_interact_pos()?;
    // Открытые и выполненные задачи переставляются каждая в своей части списка.
    if !rows.iter().any(|(id, _)| *id == dragged.0) {
        return None;
    }
    let (_, last) = rows.last()?;
    let next = rows.iter().find(|(_, rect)| pointer.y < rect.center().y);
    let y = next.map_or(last.bottom(), |(_, rect)| rect.top()) - 2.0;
    ui.painter()
        .hline(last.x_range(), y, Stroke::new(2.0, style::BORDER_FOCUS));

    // У края длинный список прокручивается сам.
    let view = ui.clip_rect();
    let step = if pointer.y < view.top() + 24.0 {
        8.0
    } else if pointer.y > view.bottom() - 24.0 {
        -8.0
    } else {
        0.0
    };
    if step != 0.0 {
        ui.scroll_with_delta(Vec2::new(0.0, step));
        ui.ctx().request_repaint();
    }

    ui.input(|input| input.pointer.any_released())
        .then(|| (dragged.0.clone(), next.map(|(id, _)| id.clone())))
}

/// Возвращает, удаляют ли задачу и правят ли её сейчас.
fn render_item(ui: &mut Ui, item: &mut TodoItem, movable: bool) -> (bool, bool) {
    let mut remove = false;
    let mut editing = false;
    ui.horizontal_top(|ui| {
        if movable {
            let (rect, grip) = ui.allocate_exact_size(Vec2::new(14.0, 20.0), Sense::drag());
            let color = if grip.hovered() || grip.dragged() {
                style::TEXT
            } else {
                style::TEXT_DIM
            };
            style::paint_icon(
                ui,
                Rect::from_center_size(rect.center(), Vec2::splat(14.0)),
                "grip-vertical",
                color,
            );
            grip.dnd_set_drag_payload(DraggedTodo(item.id.clone()));
            grip.on_hover_text("Перетащить")
                .on_hover_and_drag_cursor(CursorIcon::Grab);
        }
        let was_done = item.done;
        ui.checkbox(&mut item.done, "");
        let width = (ui.available_width() - 28.0).max(80.0);
        ui.vertical(|ui| {
            ui.set_width(width);
            let color = if was_done { style::TEXT_DIM } else { style::TEXT };
            ui.spacing_mut().item_spacing.y = 3.0;
            // Название и описание правятся на месте, длинные переносятся на новую строку.
            let title = ui.add(
                TextEdit::multiline(&mut item.title)
                    .id_salt("title")
                    .font(style::regular(13.0))
                    .text_color(color)
                    .frame(egui::Frame::NONE)
                    .margin(Margin::ZERO)
                    .desired_rows(1)
                    .return_key(None)
                    .desired_width(width),
            );
            editing |= title.has_focus();
            // У выполненной задачи пустое описание не занимает места.
            if !was_done || !item.details.is_empty() {
                let details = ui.add(
                    TextEdit::multiline(&mut item.details)
                        .id_salt("details")
                        .hint_text(RichText::new("Описание").font(style::regular(11.5)))
                        .font(style::regular(11.5))
                        .text_color(style::TEXT_MUTED)
                        .frame(egui::Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_rows(1)
                        .desired_width(width),
                );
                editing |= details.has_focus();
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
    (remove, editing)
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
                    render_list(ui, &mut app.sidebar, &target_id, 380.0);
                    ui.add_space(8.0);
                });
            close |= modal::footer(ui);
        });
    if close {
        // Закрытие не теряет набранное, даже если «плюс» не нажали.
        app.sidebar.add_typed_todo(&target_id);
        app.sidebar.todo_target = None;
        app.sidebar.todo_query.clear();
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
        let instruction = app.node_system_instruction(&target, None).unwrap();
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

    struct Window {
        app: PolygramApp,
        directory: std::path::PathBuf,
        context: egui::Context,
        texts: Vec<(String, Rect)>,
    }

    impl Window {
        fn new(name: &str, target_id: &str) -> Self {
            let (mut app, directory) = test_app(name);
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
            app.sidebar.open_todo(target_id);
            let context = egui::Context::default();
            polygram_canvas::register_inter_fonts(&context);
            Self {
                app,
                directory,
                context,
                texts: Vec::new(),
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            let mut input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            input.events = events;
            let output = run_ui(&self.context, input, |ctx| render(&mut self.app, ctx));
            self.texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => {
                        Some((text.galley.text().to_owned(), text.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect();
        }

        fn settle(&mut self) {
            for _ in 0..3 {
                self.frame(Vec::new());
            }
        }

        fn shows(&self, text: &str) -> bool {
            self.texts.iter().any(|(shown, _)| shown == text)
        }

        fn at(&self, text: &str) -> egui::Pos2 {
            let found = self.texts.iter().find(|(shown, _)| shown == text);
            found.unwrap_or_else(|| panic!("{text}: {:?}", self.texts)).1.center()
        }

        fn mouse(&mut self, pos: egui::Pos2, pressed: bool) {
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }

        fn click(&mut self, pos: egui::Pos2) {
            self.mouse(pos, true);
            self.mouse(pos, false);
            self.settle();
        }

        fn write(&mut self, text: &str) {
            self.frame(vec![egui::Event::Text(text.to_owned())]);
            self.settle();
        }

        fn press(&mut self, key: Key) {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            self.settle();
        }

        fn titles(&self, target_id: &str) -> Vec<&str> {
            let items = self.app.sidebar.todos.get(target_id).into_iter().flatten();
            items.map(|item| item.title.as_str()).collect()
        }

        fn close(self) {
            drop(self.app);
            std::fs::remove_dir_all(self.directory).expect("remove todo directory");
        }
    }

    #[test]
    fn closing_the_window_keeps_the_typed_task() {
        let mut window = Window::new("todo_done", "205");
        window.settle();
        for (task, close) in [("Первая", "Готово"), ("Вторая", "Escape"), ("  ", "Готово")] {
            window.app.sidebar.open_todo("205");
            window.settle();
            let field = window.at("Новая задача");
            window.click(field);
            window.write(task);
            if close == "Escape" {
                window.press(Key::Escape);
            } else {
                let button = window.at(close);
                window.click(button);
            }
            assert!(window.app.sidebar.todo_target.is_none());
        }
        assert_eq!(window.titles("205"), ["Первая", "Вторая"]);
        window.app.sidebar.todo_input = "Моя".to_owned();
        window.app.sidebar.open_todo("205");
        assert_eq!(window.titles(USER_ROOT_ID), ["Моя"]);
        assert_eq!(window.titles("205"), ["Первая", "Вторая"]);
        window.close();
    }

    #[test]
    fn window_shows_tasks_of_the_opened_chat() {
        let mut window = Window::new("todo_window", AGENT_ROOT_ID);
        let sidebar = &mut window.app.sidebar;
        sidebar.record_todo(USER_ROOT_ID, "Моя задача", "", false, None);
        sidebar.record_todo(AGENT_ROOT_ID, "Позвонить", "", false, None);
        window.settle();
        assert!(window.shows("Позвонить") && window.shows("Поли"));
        assert!(!window.shows("Моя задача"));
        window.close();
    }

    #[test]
    fn anyone_can_get_a_task_by_hand() {
        for target_id in [USER_ROOT_ID, AGENT_ROOT_ID, "205"] {
            let mut window = Window::new(&format!("todo_add_{target_id}"), target_id);
            window.settle();
            let field = window.at("Новая задача");
            window.click(field);
            window.write("Первая");
            window.press(Key::Enter);
            // Поле остаётся активным: следующую задачу можно писать сразу.
            window.write("Вторая");
            let button = window
                .context
                .content_rect()
                .center()
                .x
                + 224.0;
            // Окно выросло на одну задачу и сдвинулось.
            window.click(egui::pos2(button, window.at("Вторая").y));
            assert_eq!(window.titles(target_id), ["Первая", "Вторая"]);
            window.close();
        }
    }

    #[test]
    fn title_and_details_are_edited_in_the_list() {
        let mut window = Window::new("todo_edit", "205");
        window
            .app
            .sidebar
            .record_todo("205", "Заказ", "", false, None);
        window.settle();
        window.click(window.at("Описание"));
        window.write("до пятницы");
        window.click(window.at("Заказ"));
        window.press(Key::End);
        window.write(" коробок");
        let item = &window.app.sidebar.todos["205"][0];
        assert_eq!((item.title.as_str(), item.details.as_str()), ("Заказ коробок", "до пятницы"));
        window.close();
    }

    #[test]
    fn search_looks_into_titles_and_details() {
        let mut window = Window::new("todo_search", "205");
        let sidebar = &mut window.app.sidebar;
        sidebar.record_todo("205", "Заказ", "коробки и скотч", false, None);
        sidebar.record_todo("205", "Звонок", "", false, None);
        sidebar.record_todo("205", "Коробки пересчитать", "", false, Some(true));
        window.settle();
        window.click(window.at("Найти задачу"));
        window.write("КОРОБКИ");
        assert!(window.shows("Заказ") && window.shows("Коробки пересчитать"));
        assert!(!window.shows("Звонок"));

        // Правка найденной задачи не прячет её под рукой.
        window.click(window.at("коробки и скотч"));
        window.press(Key::End);
        for _ in 0.."коробки и скотч".chars().count() {
            window.press(Key::Backspace);
        }
        assert!(window.shows("Заказ"));
        assert_eq!(window.app.sidebar.todos["205"][0].details, "");

        window.click(window.at("КОРОБКИ"));
        assert!(!window.shows("Заказ"));
        window.write("???");
        assert!(window.shows("Ничего не найдено"));
        window.close();
    }

    #[test]
    fn tasks_are_reordered_by_dragging() {
        let mut window = Window::new("todo_drag", "205");
        for title in ["Первая", "Вторая", "Третья"] {
            window.app.sidebar.record_todo("205", title, "", false, None);
        }
        window
            .app
            .sidebar
            .record_todo("205", "Готовая", "", false, Some(true));
        window.settle();
        let left = window.context.content_rect().center().x - 233.0;
        let drag = |window: &mut Window, from: &str, to: &str, shift: f32| {
            let (from, to) = (window.at(from).y, window.at(to).y);
            window.mouse(egui::pos2(left, from), true);
            for y in [from + 8.0, to + shift, to + shift] {
                window.frame(vec![egui::Event::PointerMoved(egui::pos2(left, y))]);
            }
            window.mouse(egui::pos2(left, to + shift), false);
            window.settle();
        };
        drag(&mut window, "Третья", "Первая", -4.0);
        assert_eq!(window.titles("205")[..3], ["Третья", "Первая", "Вторая"]);
        drag(&mut window, "Третья", "Вторая", 30.0);
        let open = window.app.sidebar.open_todo_lines("205");
        assert_eq!(open, ["Первая", "Вторая", "Третья"]);
        // Выполненные остаются в своей части списка.
        assert!(window.app.sidebar.todos["205"].iter().any(|item| item.done && item.title == "Готовая"));
        window.close();
    }
}

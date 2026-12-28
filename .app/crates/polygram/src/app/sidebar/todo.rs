//! To-Do пользователя, Поли, Отделов и Процессов: список задач прямо в Polygram.

use chrono::{Duration, NaiveDateTime, NaiveTime};
use egui::{
    CornerRadius, CursorIcon, Key, Margin, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui,
    Vec2,
};
use serde::{Deserialize, Serialize};

use super::{
    model::USER_ROOT_ID,
    sessions::{SessionLink, SessionStatus},
    state::{NodeEntityKind, SidebarState},
    style,
};
use egui_lucide::Lucide;
use crate::app::{controls, id::unique_id, interaction::metric::kit::note, interaction::metric::moment::{show_date, show_time, Moment}};

/// Уже этой ширины срок и состояние уходят под название.
const WIDE_ROW: f32 = 560.0;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoState {
    #[default]
    Open,
    /// Дальше может только человек.
    Waiting,
    Frozen,
}

impl TodoState {
    const ALL: [Self; 3] = [Self::Open, Self::Waiting, Self::Frozen];

    pub fn title(self) -> &'static str {
        match self {
            Self::Open => "открыта",
            Self::Waiting => "ждёт меня",
            Self::Frozen => "заморожено",
        }
    }

    pub fn from_code(code: &str) -> Result<Self, String> {
        match code {
            "open" => Ok(Self::Open),
            "waiting" => Ok(Self::Waiting),
            "frozen" => Ok(Self::Frozen),
            other => Err(format!("Неизвестное состояние задачи: {other}")),
        }
    }

    fn is_open(&self) -> bool {
        *self == Self::Open
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct TodoItem {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub details: String,
    pub done: bool,
    /// Срок по местным часам; полночь означает весь день.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<NaiveDateTime>,
    /// Когда напомнить о сроке в следующий раз.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remind: Option<NaiveDateTime>,
    #[serde(skip_serializing_if = "TodoState::is_open")]
    pub state: TodoState,
    /// Заметка, поручение из которой стало этой задачей.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Чат, где задачу выполняют.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work: Option<SessionLink>,
}

/// На каком шаге задача. Кроме отметок самой задачи, видно, что происходит в её чате.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    Waiting,
    Working,
    Next,
    Frozen,
    Done,
}

impl Stage {
    pub fn title(self) -> &'static str {
        match self {
            Self::Waiting => "Ждёт Вас",
            Self::Working => "В работе",
            Self::Next => "Дальше",
            Self::Frozen => "Заморожено",
            Self::Done => "Выполнено",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Waiting => "bell",
            Self::Working => "loader",
            Self::Next => "circle",
            Self::Frozen => "snowflake",
            Self::Done => "check",
        }
    }
}

/// Раздел общего списка.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Group {
    Waiting,
    Today,
    Later,
    Frozen,
    Done,
}

impl Group {
    const ALL: [Self; 5] = [Self::Waiting, Self::Today, Self::Later, Self::Frozen, Self::Done];

    fn title(self) -> &'static str {
        match self {
            Self::Waiting => "Ждёт меня",
            Self::Today => "Сегодня и раньше",
            Self::Later => "Дальше",
            Self::Frozen => "Заморожено",
            Self::Done => "Выполнено",
        }
    }
}

impl TodoItem {
    fn group(&self, now: NaiveDateTime) -> Group {
        match self.state {
            _ if self.done => Group::Done,
            TodoState::Waiting => Group::Waiting,
            TodoState::Frozen => Group::Frozen,
            TodoState::Open if self.due.is_some_and(|due| due.date() <= now.date()) => Group::Today,
            TodoState::Open => Group::Later,
        }
    }

    /// Ставит срок и напоминания: за день до него и в сам срок. Срок на весь день напоминает в 9 утра.
    pub fn set_due(&mut self, due: Option<NaiveDateTime>, now: NaiveDateTime) {
        self.due = due;
        self.remind = self.due_moment().and_then(|moment| [moment - Duration::days(1), moment].into_iter().find(|remind| *remind > now));
    }

    fn due_moment(&self) -> Option<NaiveDateTime> {
        self.due.map(|due| if due.time() == NaiveTime::MIN { due + Duration::hours(9) } else { due })
    }

    /// Отмечает напоминание показанным и называет срок. Сделанная и замороженная задачи молчат.
    pub fn take_reminder(&mut self, now: NaiveDateTime) -> Option<String> {
        self.remind = self.due_moment().filter(|moment| *moment > now);
        (!self.done && self.state != TodoState::Frozen).then(|| self.due_text(now))
    }

    pub fn is_late(&self, now: NaiveDateTime) -> bool {
        self.due.is_some_and(|due| if due.time() == NaiveTime::MIN { due.date() < now.date() } else { due < now })
    }

    fn due_text(&self, now: NaiveDateTime) -> String {
        let Some(due) = self.due else { return "Срок".to_owned() };
        let date = show_date(due.date(), now.date());
        // «завтра, 27 декабря» в строке списка слишком длинно.
        let date = date.split_once(", ").map_or(date.as_str(), |(near, _)| near);
        if due.time() == NaiveTime::MIN { date.to_owned() } else { format!("{date}, {}", show_time(due.time())) }
    }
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
    pub fn stage(&self, item: &TodoItem) -> Stage {
        match item.state {
            _ if item.done => return Stage::Done,
            TodoState::Frozen => return Stage::Frozen,
            TodoState::Waiting => return Stage::Waiting,
            TodoState::Open => {}
        }
        let Some((work, session)) = item.work.as_ref().and_then(|work| Some((work, self.session(&work.target_id, &work.session_id)?))) else {
            return Stage::Next;
        };
        match session.status {
            SessionStatus::Running => Stage::Working,
            SessionStatus::AwaitingHuman | SessionStatus::Error => Stage::Waiting,
            // Поли раздала работу и закончила ход: задача идёт у исполнителей.
            SessionStatus::Done => {
                let mut handed = self.sessions.values().flatten().filter(|session| session.source.as_ref() == Some(work));
                if handed.any(|session| session.status == SessionStatus::Running) { Stage::Working } else { Stage::Waiting }
            }
        }
    }

    pub(super) fn stage_count(&self, stage: Stage) -> usize {
        self.todos.values().flatten().filter(|item| self.stage(item) == stage).count()
    }

    pub fn todo(&self, id: &str) -> Option<(&str, &TodoItem)> {
        self.todos.iter().find_map(|(owner, items)| Some((owner.as_str(), items.iter().find(|item| item.id == id)?)))
    }

    pub fn todo_mut(&mut self, id: &str) -> Option<&mut TodoItem> {
        self.todos.values_mut().flatten().find(|item| item.id == id)
    }

    /// Набранное и не добавленное остаётся в том списке, где его печатали.
    fn own_todo_input(&mut self, target_id: &str) {
        if self.todo_owner != target_id {
            let owner = std::mem::replace(&mut self.todo_owner, target_id.to_owned());
            self.add_typed_todo(&owner);
            self.todo_query.clear();
        }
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
    ) -> &mut TodoItem {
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
                ..TodoItem::default()
            });
            return items.last_mut().expect("задача только что добавлена");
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
        item
    }

    /// Открытые задачи узла для его агента.
    pub fn open_todo_lines(&self, target_id: &str) -> Vec<String> {
        self.open_todos(target_id)
            .map(|item| {
                let mut line = item.title.clone();
                if let Some(due) = item.due {
                    let whole_day = due.time() == NaiveTime::MIN;
                    line += &format!(" (срок {})", due.format(if whole_day { "%d.%m.%Y" } else { "%d.%m.%Y %H:%M" }));
                }
                line += match item.state {
                    TodoState::Open => "",
                    TodoState::Waiting => " (ждёт человека)",
                    TodoState::Frozen => " (заморожено, не начинать)",
                };
                if !item.details.is_empty() {
                    line += &format!(": {}", item.details.replace('\n', "; "));
                }
                line
            })
            .collect()
    }

    /// Сколько открытых задач видно на вкладке узла: у «Я» это задачи всей карты.
    pub(super) fn open_todo_count(&self, target_id: &str) -> usize {
        let all = target_id == USER_ROOT_ID;
        self.todos.iter().filter(|(owner, _)| all || *owner == target_id).flat_map(|(_, items)| items).filter(|item| !item.done).count()
    }

    /// Узлу нужен человек: ответить агенту или принять результат.
    pub(crate) fn waits_for_me(&self, owner: &str) -> bool {
        self.asks_me(owner) || self.open_cards(owner).next().is_some()
    }

    /// Агент этого узла остановился и ждёт человека.
    pub(crate) fn asks_me(&self, owner: &str) -> bool {
        self.node_configs.get(owner).is_none_or(|config| config.entity != NodeEntityKind::Human)
            && self.sessions.get(owner).into_iter().flatten().any(|session| session.status == SessionStatus::AwaitingHuman)
    }

    /// Чаты, где агент остановился и ждёт человека: по одной последней сессии на узел.
    fn waiting_chats(&self, target_id: &str) -> Vec<(String, SessionLink)> {
        self.sessions
            .iter()
            .filter(|(owner, _)| target_id == USER_ROOT_ID || *owner == target_id)
            .filter(|(owner, _)| self.asks_me(owner))
            .filter_map(|(owner, sessions)| {
                let session = sessions.iter().rev().find(|session| session.status == SessionStatus::AwaitingHuman)?;
                Some((session.title.clone(), SessionLink { target_id: owner.clone(), session_id: session.id.clone() }))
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

/// Вкладка «Задачи»: у «Я» собраны задачи всей карты. Возвращает чат, который открывают.
pub(super) fn render_tab(ui: &mut Ui, state: &mut SidebarState, target_id: &str) -> Option<SessionLink> {
    state.own_todo_input(target_id);
    render_new_task(ui, state, target_id);
    ui.add_space(4.0);
    search_field(ui, &mut state.todo_query, "Найти задачу");
    ui.add_space(8.0);
    let mut opened = None;
    egui::ScrollArea::vertical()
        .id_salt(("todo_list", target_id))
        .auto_shrink([false, true])
        .show(ui, |ui| opened = render_items(ui, state, target_id));
    opened
}

fn group_title(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).font(style::semibold(12.5)).color(style::TEXT_MUTED));
    ui.add_space(2.0);
}

fn waiting_row(ui: &mut Ui, title: &str, owner: Option<&str>) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 90.0).max(80.0));
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(RichText::new(title).font(style::regular(13.0)).color(style::TEXT)).truncate());
            let place = owner.map_or_else(|| "Ответ в чате".to_owned(), |owner| format!("Ответ в чате: {owner}"));
            ui.add(egui::Label::new(RichText::new(place).font(style::regular(11.5)).color(style::TEXT_MUTED)).truncate());
        });
        clicked = controls::low_button(ui, "Открыть");
    });
    ui.add_space(4.0);
    clicked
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

pub(super) fn search_field(ui: &mut Ui, query: &mut String, hint: &str) {
    let width = ui.available_width();
    let field = text_field(ui, query, hint, width, 32);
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

pub(super) fn text_field(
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

fn render_items(ui: &mut Ui, state: &mut SidebarState, target_id: &str) -> Option<SessionLink> {
    let all = target_id == USER_ROOT_ID;
    let now = chrono::Local::now().naive_local();
    let query = state.todo_query.trim().to_lowercase();
    let names = std::mem::take(&mut state.node_names);
    let name_of = |owner: &str| names.get(owner).map(String::as_str).filter(|_| all && owner != USER_ROOT_ID);
    // Задача, которую сейчас правят, не исчезает из найденного и не меняет раздел на середине слова.
    let edited = ui.scope_id().with("edited");
    let kept: Option<String> = ui.data(|data| data.get_temp(edited)).flatten();
    let mut editing_now: Option<String> = None;
    let mut found: Vec<(Group, String, usize)> = Vec::new();
    for (owner, items) in state.todos.iter().filter(|(owner, _)| all || *owner == target_id) {
        for (index, item) in items.iter().enumerate() {
            if matches(item, &query) || kept.as_ref() == Some(&item.id) {
                found.push((item.group(now), owner.clone(), index));
            }
        }
    }
    let chats: Vec<_> = state.waiting_chats(target_id).into_iter().filter(|(title, _)| title.to_lowercase().contains(&query)).collect();
    if found.is_empty() && chats.is_empty() {
        let text = if query.is_empty() { "Открытых задач нет" } else { "Ничего не найдено" };
        ui.label(RichText::new(text).font(style::regular(12.5)).color(style::TEXT_DIM));
    }
    let (mut opened, mut removed, mut moved) = (None, None, None);
    for group in Group::ALL {
        let mut rows: Vec<_> = found.iter().filter(|(own, _, _)| *own == group).map(|(_, owner, index)| (owner.clone(), *index)).collect();
        if group == Group::Today {
            rows.sort_by_key(|(owner, index)| state.todos[owner][*index].due);
        }
        let chats = if group == Group::Waiting { chats.as_slice() } else { &[] };
        if rows.is_empty() && chats.is_empty() {
            continue;
        }
        if group == Group::Done {
            // Выполненное не мешает: раскрывается нажатием, а поиск показывает его сразу.
            let sign = if state.todo_done_open || !query.is_empty() { "Скрыть" } else { "Показать" };
            ui.add_space(8.0);
            let text = RichText::new(format!("Выполнено: {}. {sign}", rows.len())).font(style::semibold(12.5)).color(style::TEXT_MUTED);
            if ui.add(egui::Label::new(text).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                state.todo_done_open = !state.todo_done_open;
            }
            if !state.todo_done_open && query.is_empty() {
                continue;
            }
        } else {
            group_title(ui, group.title());
        }
        for (title, link) in chats {
            if ui.push_id(&link.session_id, |ui| waiting_row(ui, title, name_of(&link.target_id))).inner {
                opened = Some(link.clone());
            }
        }
        // Порядок найденных задач не меняют: между ними есть скрытые. Срочные стоят по сроку.
        let movable = query.is_empty() && group != Group::Today;
        let mut places: Vec<(String, Rect)> = Vec::new();
        for (owner, index) in rows {
            let Some(item) = state.todos.get_mut(&owner).and_then(|items| items.get_mut(index)) else { continue };
            let row = ui.push_id(item.id.clone(), |ui| render_item(ui, item, name_of(&owner), movable, now));
            let (remove, editing) = row.inner;
            if remove {
                removed = Some(item.id.clone());
            }
            if editing {
                editing_now = Some(item.id.clone());
            }
            places.push((item.id.clone(), row.response.rect));
        }
        if movable {
            moved = moved.or(drop_place(ui, &places));
        }
    }
    if let Some((id, after)) = moved {
        for items in state.todos.values_mut().filter(|items| items.iter().any(|item| item.id == id)) {
            // В общем списке ниже может стоять задача другого узла.
            let before = after.iter().find(|next| items.iter().any(|item| item.id == **next));
            move_todo(items, &id, before.map(String::as_str));
        }
    }
    ui.data_mut(|data| data.insert_temp(edited, editing_now));
    if let Some(id) = removed {
        for items in state.todos.values_mut() {
            items.retain(|item| item.id != id);
        }
    }
    state.node_names = names;
    opened
}

/// Куда ведёт строка задачи.
pub(super) enum Leave {
    Note(String),
    Chat(SessionLink),
}

/// Сколько задач рисуется сразу: у компании их могут быть тысячи.
const SHOWN: usize = 100;

/// Задачи всей карты на одном шаге. Их можно править, отмечать и удалять прямо здесь.
pub(super) fn render_column(ui: &mut Ui, state: &mut SidebarState, stage: Stage) -> Option<Leave> {
    let now = chrono::Local::now().naive_local();
    let mut rows: Vec<(Option<NaiveDateTime>, String, usize)> = Vec::new();
    for (owner, items) in &state.todos {
        for (index, item) in items.iter().enumerate().filter(|(_, item)| state.stage(item) == stage) {
            rows.push((item.due.filter(|_| stage != Stage::Done), owner.clone(), index));
        }
    }
    if rows.is_empty() {
        let text = if stage == Stage::Done { "Пока ничего не выполнено." } else { "Новых задач нет." };
        ui.label(RichText::new(text).font(style::regular(12.5)).color(style::TEXT_MUTED));
        return None;
    }
    if stage == Stage::Done {
        rows.reverse();
    } else {
        // Со сроком раньше, ближайшие первыми.
        rows.sort_by_key(|(due, _, _)| (due.is_none(), *due));
    }
    let limit = ui.scope_id().with(("shown", stage.title()));
    let shown: usize = ui.data(|data| data.get_temp(limit)).unwrap_or(SHOWN);
    let (mut leave, mut removed) = (None, None);
    let all = rows.len();
    for (_, owner, index) in rows.into_iter().take(shown) {
        let name = state.catalog.get(&owner).filter(|_| owner != USER_ROOT_ID).map(|target| target.name.clone());
        let Some(item) = state.todos.get_mut(&owner).and_then(|items| items.get_mut(index)) else { continue };
        let (id, note, work) = (item.id.clone(), item.note.clone(), item.work.clone());
        ui.push_id(&id, |ui| {
            if render_item(ui, item, name.as_deref(), false, now).0 {
                removed = Some(id.clone());
            }
            let note = note.and_then(|id| Some((format!("Из заметки «{}»", state.notes.get(&id)?.name()), Leave::Note(id))));
            let chat = work.map(|work| ("Открыть чат".to_owned(), Leave::Chat(work)));
            for (label, target) in note.into_iter().chain(chat) {
                let text = RichText::new(label).font(style::regular(11.5)).color(style::TEXT_MUTED);
                ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    let link = egui::Label::new(text).truncate().selectable(false).sense(Sense::click());
                    if ui.add(link).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        leave = Some(target);
                    }
                });
            }
            ui.add_space(6.0);
        });
    }
    if all > shown && controls::plain_button(ui, &format!("Показать ещё: {}", all - shown)) {
        ui.data_mut(|data| data.insert_temp(limit, shown + SHOWN));
    }
    if let Some(id) = removed {
        for items in state.todos.values_mut() {
            items.retain(|item| item.id != id);
        }
    }
    leave
}

/// Показывает линией место перетаскиваемой задачи среди `rows` и возвращает задачи ниже него, когда её отпустили.
fn drop_place(ui: &Ui, rows: &[(String, Rect)]) -> Option<(String, Vec<String>)> {
    let dragged = egui::DragAndDrop::payload::<DraggedTodo>(ui.ctx())?;
    let pointer = ui.ctx().pointer_interact_pos()?;
    // Открытые и выполненные задачи переставляются каждая в своей части списка.
    if !rows.iter().any(|(id, _)| *id == dragged.0) {
        return None;
    }
    let (_, last) = rows.last()?;
    let below = rows.iter().position(|(_, rect)| pointer.y < rect.center().y).unwrap_or(rows.len());
    let next = rows.get(below);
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
        .then(|| (dragged.0.clone(), rows[below..].iter().map(|(id, _)| id.clone()).collect()))
}

/// Возвращает, удаляют ли задачу и правят ли её сейчас.
fn render_item(ui: &mut Ui, item: &mut TodoItem, owner: Option<&str>, movable: bool, now: NaiveDateTime) -> (bool, bool) {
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
        controls::checkbox(ui, &mut item.done, "");
        let wide = ui.available_width() > WIDE_ROW;
        let width = (ui.available_width() - if wide { 268.0 } else { 28.0 }).max(80.0);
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
            if let Some(owner) = owner {
                ui.label(RichText::new(owner).font(style::regular(11.5)).color(style::TEXT_MUTED));
                ui.add_space(4.0);
            }
            if !wide && !was_done {
                ui.horizontal(|ui| {
                    due_button(ui, item, now);
                    state_button(ui, item);
                });
            }
        });
        if wide {
            ui.allocate_ui_with_layout(Vec2::new(232.0, 20.0), egui::Layout::right_to_left(egui::Align::Min), |ui| {
                ui.set_min_width(232.0);
                if !was_done {
                    state_button(ui, item);
                    due_button(ui, item, now);
                }
            });
        }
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

fn small(text: &str, color: egui::Color32) -> RichText {
    RichText::new(text).font(style::regular(11.5)).color(color)
}

fn state_button(ui: &mut Ui, item: &mut TodoItem) {
    let color = if item.state == TodoState::Open { style::TEXT_DIM } else { style::TEXT_SECONDARY };
    controls::menu(ui, None, small(item.state.title(), color), true, |ui| {
        ui.set_width(180.0);
        for state in TodoState::ALL {
            if controls::menu_item(ui, None, state.title(), item.state == state) {
                item.state = state;
            }
        }
    });
}

fn due_button(ui: &mut Ui, item: &mut TodoItem, now: NaiveDateTime) {
    let color = if item.is_late(now) {
        style::LIVE_RED
    } else if item.due.is_some() {
        style::TEXT_SECONDARY
    } else {
        style::TEXT_DIM
    };
    let button = controls::low(ui, Lucide::Calendar, small(&item.due_text(now), color));
    egui::Popup::from_toggle_button_response(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let id = ui.id().with("due");
            let shown = ui.data(|data| data.get_temp::<(Option<NaiveDateTime>, Moment)>(id));
            let mut moment = match shown {
                Some((due, moment)) if due == item.due => moment,
                _ => Moment::new(item.due.map(|due| due.date()), item.due.map(|due| due.time()).filter(|time| *time != NaiveTime::MIN)),
            };
            ui.set_width(460.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            moment.ui(ui, true);
            if item.due != moment.value() {
                item.set_due(moment.value(), now);
            }
            if item.due.is_some() && controls::plain_button(ui, "Убрать срок") {
                item.set_due(None, now);
                moment = Moment::default();
            }
            note(ui, "Напомню за день и в срок");
            ui.data_mut(|data| data.insert_temp(id, (item.due, moment)));
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::mcp::commands::execute;
    use crate::app::sidebar::model::{SidebarTarget, AGENT_ROOT_ID};
    use crate::app::PolygramApp;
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
        target: String,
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
            let context = egui::Context::default();
            polygram_canvas::register_inter_fonts(&context);
            Self {
                app,
                directory,
                context,
                texts: Vec::new(),
                target: target_id.to_owned(),
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            let mut input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            input.events = events;
            let output = run_ui(&self.context, input, |ctx| {
                egui::Area::new(egui::Id::new("todo")).fixed_pos([360.0, 100.0]).show(ctx, |ui| {
                    ui.set_width(480.0);
                    ui.set_min_height(680.0);
                    render_tab(ui, &mut self.app.sidebar, &self.target);
                });
            });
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
    fn typed_task_stays_with_the_node_where_it_was_typed() {
        let mut window = Window::new("todo_typed", USER_ROOT_ID);
        window.settle();
        window.click(window.at("Новая задача"));
        window.write("Моя");
        window.target = "205".to_owned();
        window.settle();
        assert_eq!(window.titles(USER_ROOT_ID), ["Моя"]);
        assert!(window.titles("205").is_empty());
        window.close();
    }

    #[test]
    fn my_list_gathers_the_whole_map_by_due_and_state() {
        let mut window = Window::new("todo_all", USER_ROOT_ID);
        let now = chrono::Local::now().naive_local();
        let sidebar = &mut window.app.sidebar;
        sidebar.node_names.insert("205".to_owned(), "Склад".to_owned());
        sidebar.record_todo(USER_ROOT_ID, "Без срока", "", false, None);
        sidebar.record_todo("205", "Просрочена", "", false, None).due = Some(now - chrono::Duration::days(2));
        sidebar.record_todo("205", "Отложена", "", false, None).state = TodoState::Frozen;
        sidebar.record_todo("205", "Решить", "", false, None).state = TodoState::Waiting;
        sidebar.record_todo("205", "Сделана", "", false, Some(true));
        window.settle();
        let order = ["Ждёт меня", "Решить", "Сегодня и раньше", "Просрочена", "Дальше", "Без срока", "Заморожено", "Отложена"];
        let heights: Vec<f32> = order.iter().map(|text| window.at(text).y).collect();
        assert!(heights.is_sorted(), "{heights:?}");
        assert!(window.shows("Склад") && !window.shows("Сделана"));
        window.click(window.at("Выполнено: 1. Показать"));
        assert!(window.shows("Сделана"));
        assert_eq!(window.app.sidebar.open_todo_count(USER_ROOT_ID), 4);
        assert!(window.app.sidebar.open_todo_lines("205").iter().any(|line| line.contains("Отложена (заморожено")));
        window.close();
    }

    #[test]
    fn window_shows_tasks_of_the_opened_chat() {
        let mut window = Window::new("todo_window", AGENT_ROOT_ID);
        let sidebar = &mut window.app.sidebar;
        sidebar.record_todo(USER_ROOT_ID, "Моя задача", "", false, None);
        sidebar.record_todo(AGENT_ROOT_ID, "Позвонить", "", false, None);
        window.settle();
        assert!(window.shows("Позвонить"));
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
            window.click(egui::pos2(824.0, window.at("Вторая").y));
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
        let left = 367.0;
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

//! «Передать Поли»: поручения из заметки становятся задачами, а заметка уходит Поли.

use std::ops::Range;

use super::{
    catalog::TargetKind,
    model::{AGENT_ROOT_ID, USER_ROOT_ID},
    note_orders,
    result_card::CardState,
    sessions::{SessionLink, SessionStatus},
    state::{ChatWidget, MessageRole},
    todo::{Stage, TodoItem},
};
use crate::app::{id::unique_id, persistence, PolygramApp};

/// Так заканчивается план Поли; под ним появляются кнопки.
pub(crate) const PLAN: &str = "Добавить на карту?";
pub(crate) const PLAN_YES: &str = "Да, добавьте на карту.";
/// Более длинную заметку агент дочитывает сам.
const INSIDE: usize = 20_000;

impl PolygramApp {
    /// Заметка или цитата из неё для сообщения в чате.
    pub(crate) fn note_widget(&self, id: &str, quote: Option<&str>) -> Option<ChatWidget> {
        let note = self.sidebar.notes.get(id)?;
        let text = quote.unwrap_or(&note.text);
        Some(ChatWidget::Note { id: id.to_owned(), title: note.name(), text: text.chars().take(INSIDE).collect(), quote: quote.is_some() })
    }

    /// Готовит сообщение и задачи. `None` — передавать нечего. Возвращает чат Поли.
    pub(crate) fn prepare_note_orders(&mut self, id: &str, only: Option<Range<usize>>) -> Option<SessionLink> {
        let note = self.sidebar.notes.get(id)?.clone();
        let catalog = self.sidebar.catalog.clone();
        let mut fresh = note_orders::orders(&note.text, &catalog);
        let any = !fresh.is_empty();
        fresh.retain(|order| order.todo.is_none() && !order.text.is_empty() && only.as_ref().is_none_or(|range| *range == order.range));
        if fresh.is_empty() && (any || note.text.trim().is_empty()) {
            return None;
        }
        self.sidebar.start_poly_session();
        let lines: Vec<String> = fresh
            .iter()
            .filter_map(|order| {
                let target = catalog.get(&order.mark)?;
                Some(format!("- {}: {}", target.label(), order.text))
            })
            .collect();
        let text = if lines.is_empty() {
            format!("Сделайте на карте то, что написано в заметке «{}».", note.name())
        } else {
            format!("Поручения из заметки «{}»:\n{}", note.name(), lines.join("\n"))
        };
        let widgets = self.note_widget(id, None).into_iter().collect();
        let event = unique_id("note-orders");
        self.sidebar.append_widget_message_once(AGENT_ROOT_ID, MessageRole::User, text, event.clone(), widgets);
        let session_id = self.sidebar.session_of_event(AGENT_ROOT_ID, &event)?;
        let work = SessionLink { target_id: AGENT_ROOT_ID.to_owned(), session_id };

        let mut text = note.text.clone();
        // С конца: места предыдущих отметок не сдвигаются.
        for order in fresh.iter().rev() {
            let (Some(target), Some(owner)) = (catalog.get(&order.mark), catalog.owner(&order.mark)) else { continue };
            let mine = owner.kind == TargetKind::Person && owner.id == USER_ROOT_ID;
            let item = TodoItem {
                id: unique_id("todo"),
                title: order.text.clone(),
                note: Some(id.to_owned()),
                // Своё дело человек делает сам.
                work: (!mine).then(|| work.clone()),
                ..TodoItem::default()
            };
            note_orders::bind(&mut text, order, &target.name, &item.id);
            self.sidebar.todos.entry(owner.id.clone()).or_default().push(item);
        }
        if text != note.text {
            self.sidebar.notes.write(id, text);
        }
        Some(work)
    }

    pub(super) fn send_note_to_poly(&mut self, id: &str, only: Option<Range<usize>>) {
        if self.prepare_note_orders(id, only).is_none() {
            return;
        }
        let started = self.queue_node_agent_reply(AGENT_ROOT_ID, 0);
        let plan = self.sidebar.notes.get(id).is_some_and(|note| !note_orders::orders(&note.text, &self.sidebar.catalog).iter().any(|order| order.todo.is_some()));
        self.sidebar.notes.notice = match started {
            Err(error) => format!("Поли не начала работу: {error}"),
            Ok(_) if plan => "Поли читает заметку. Ответ придёт в её чат.".to_owned(),
            Ok(_) => String::new(),
        };
        persistence::save_now(self);
    }

    /// Что Поли знает о поручениях из заметки в этом чате. Добавляется к сообщению для модели, человек его не видит.
    pub(crate) fn note_orders_context(&self, session_id: &str) -> String {
        let from_note = self.sidebar.chats.get(AGENT_ROOT_ID).into_iter().flatten().any(|message| {
            message.session_id.as_deref() == Some(session_id) && message.event_id.as_deref().is_some_and(|event| event.starts_with("note-orders"))
        });
        if !from_note {
            return String::new();
        }
        let mut lines = Vec::new();
        for (owner, items) in &self.sidebar.todos {
            let linked = |item: &&TodoItem| item.work.as_ref().is_some_and(|work| work.target_id == AGENT_ROOT_ID && work.session_id == session_id);
            lines.extend(items.iter().filter(linked).filter(|item| !item.done).map(|item| format!("- todo_id {}: узел {owner}, «{}»", item.id, item.title)));
        }
        let mut context = "\n\n[Polygram] Человек передал заметку. Сначала прочитай живую карту. ".to_owned();
        if !lines.is_empty() {
            context += &format!(
                "Задачи по поручениям уже созданы, новых fix_task для них не создавай:\n{}\nРаботу исполнителя-агента передай через send_message \
                 с его target_id и todo_id задачи. ",
                lines.join("\n")
            );
        }
        context += &if self.poly_autopilot() {
            "Автопилот включён: изменения карты, о которых просит заметка, сделай сразу.".to_owned()
        } else {
            format!(
                "Если для заметки надо создать, изменить или удалить что-то на карте, сначала только перечисли, что именно появится и где, и закончи \
                 ответ строкой «{PLAN}». Меняй карту после согласия человека."
            )
        };
        context
    }

    /// Привязывает задачу к чату исполнителя, которому Поли её передала.
    pub(crate) fn hand_todo(&mut self, todo: &str, target_id: &str, event_id: &str) {
        let Some(session_id) = self.sidebar.session_of_event(target_id, event_id) else { return };
        // Исполнитель получает только свою задачу.
        let own = self.sidebar.todo(todo).is_some_and(|(owner, _)| owner == target_id);
        if let Some(item) = self.sidebar.todo_mut(todo).filter(|_| own) {
            item.work = Some(SessionLink { target_id: target_id.to_owned(), session_id });
        }
    }

    /// Закрывает задачи, чья работа принята: человеком в карточке или автопилотом.
    pub(crate) fn settle_todos(&mut self) {
        let mut ready = Vec::new();
        for (owner, items) in &self.sidebar.todos {
            for item in items.iter().filter(|item| !item.done) {
                let Some(work) = &item.work else { continue };
                let finished = self.sidebar.session(&work.target_id, &work.session_id).is_some_and(|session| session.status == SessionStatus::Done);
                if !finished || self.sidebar.stage(item) != Stage::Waiting {
                    continue;
                }
                let cards = self.sidebar.chats.get(&work.target_id).into_iter().flatten().filter(|message| message.session_id.as_ref() == Some(&work.session_id));
                let accepted = cards.filter_map(|message| message.result.as_deref()).next_back().is_some_and(|card| card.state() == CardState::Accepted);
                if accepted || self.poly_autopilot() || self.accepts_alone(owner).is_some() {
                    ready.push(item.id.clone());
                }
            }
        }
        for id in &ready {
            if let Some(item) = self.sidebar.todo_mut(id) {
                item.done = true;
            }
        }
        if !ready.is_empty() {
            persistence::save_now(self);
        }
    }

    /// Человек принял работу по задаче. Ждущие карточки её чата принимаются вместе с ней.
    pub(crate) fn accept_todo(&mut self, id: &str) {
        let work = self.sidebar.todo(id).and_then(|(_, item)| item.work.clone());
        if let Some(work) = work {
            let cards = self.sidebar.open_cards(&work.target_id).filter(|(_, message, _)| message.session_id.as_ref() == Some(&work.session_id));
            let cards: Vec<(usize, bool)> = cards.map(|(index, _, card)| (index, card.state() == CardState::Waiting)).collect();
            if cards.iter().any(|(_, proved)| !proved) {
                self.sidebar.notes.notice = "Результат без доказательства не засчитывается. Приложите его в чате или верните работу.".to_owned();
                self.open_session(&work);
                return;
            }
            let user = self.user_shown();
            for (index, _) in cards {
                if let Err(error) = self.accept_result(&work.target_id, index, &user) {
                    // Непринятый результат не закрывает задачу.
                    self.sidebar.notes.notice = error;
                    return;
                }
            }
        }
        if let Some(item) = self.sidebar.todo_mut(id) {
            item.done = true;
        }
        persistence::save_now(self);
    }
}

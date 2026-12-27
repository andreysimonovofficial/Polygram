//! Уведомления Windows: агент закончил, ждёт человека или подошёл срок задачи.
//!
//! События находятся сравнением сессий, поэтому видны и работы, которые шли на сервере.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::meetings::is_meeting;
use super::sidebar::model::{AGENT_ROOT_ID, USER_ROOT_ID};
use super::sidebar::sessions::{ChatSession, SessionLink, SessionStatus};
use super::sidebar::state::{MessageRole, Tab};
use super::PolygramApp;

mod toast;

const CHECK: Duration = Duration::from_secs(1);
const TEXT: usize = 160;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Place {
    Session(SessionLink),
    Meeting(String),
    Tasks,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Notice {
    pub title: String,
    pub text: String,
    pub place: Place,
}

#[derive(Default)]
pub struct Notices {
    checked: Option<Instant>,
    /// Состояния сессий при прошлой проверке; `None` — проверки ещё не было.
    known: Option<HashMap<String, (SessionStatus, Option<String>)>>,
    toaster: Option<toast::Toaster>,
}

/// Начало текста без знаков разметки.
fn short(text: &str) -> String {
    let plain = text.replace("**", "").replace(['`', '#'], "").replace("[[", "").replace("]]", "");
    let words: Vec<&str> = plain.split_whitespace().collect();
    let line = words.join(" ");
    if line.chars().count() <= TEXT {
        return line;
    }
    line.chars().take(TEXT - 1).collect::<String>() + "…"
}

impl PolygramApp {
    fn node_title(&self, id: &str) -> String {
        if id == AGENT_ROOT_ID {
            return "Поли".to_owned();
        }
        self.canvas.objects.iter().find(|object| object.id == id).map(|object| object.name.clone()).unwrap_or_default()
    }

    /// Человек прямо сейчас смотрит на этот чат.
    fn is_reading(&self, node: &str, focused: bool) -> bool {
        focused
            && !self.in_background()
            && self.sidebar.is_shown()
            && (self.sidebar.tab == Tab::Chat || is_meeting(node))
            && self.sidebar.selected_tree.as_deref() == Some(node)
    }

    /// Что случилось после прошлой проверки. Первая проверка только запоминает.
    fn news(&mut self, focused: bool) -> Vec<Notice> {
        let mut found: Vec<(String, ChatSession)> = Vec::new();
        let mut now = HashMap::new();
        for (node, sessions) in &self.sidebar.sessions {
            for session in sessions {
                let state = (session.status, session.finished.clone());
                if let Some(known) = &self.notices.known {
                    if session.status != SessionStatus::Running && known.get(&session.id) != Some(&state) {
                        found.push((node.clone(), session.clone()));
                    }
                }
                now.insert(session.id.clone(), state);
            }
        }
        self.notices.known = Some(now);
        let mut news = Vec::new();
        for (node, session) in found {
            let waits = session.status == SessionStatus::AwaitingHuman;
            // О Совещании сообщает его итог, а не каждая реплика.
            if session.of_meeting() && !waits {
                continue;
            }
            // За другого человека отвечает он сам, а свой ответ новостью не бывает.
            if waits && !self.sidebar.waits_for_me(&node) || !waits && self.sidebar.node_entity(&node).is_person() {
                continue;
            }
            // Ответ на поручение получит поручивший отдел, он и подведёт итог.
            if session.source.is_some() && !waits || self.is_reading(&node, focused) {
                continue;
            }
            let last = self.sidebar.chats.get(&node).into_iter().flatten().rev();
            let mut last = last.filter(|message| message.session_id.as_deref() == Some(session.id.as_str()));
            let Some(message) = last.next().filter(|message| waits || message.role == MessageRole::Agent) else { continue };
            let title = match session.status {
                SessionStatus::AwaitingHuman => "Ждёт тебя",
                SessionStatus::Error => "Не получилось",
                _ => "Новый ответ",
            };
            news.push(Notice {
                title: format!("{title}: {}", self.node_title(&node)),
                text: short(&message.text),
                place: Place::Session(SessionLink { target_id: node.clone(), session_id: session.id.clone() }),
            });
            self.sidebar.unread.insert(node);
        }
        news
    }

    /// Обсуждения, законченные, пока человек смотрел в другое место.
    fn meeting_news(&mut self, focused: bool) -> Vec<Notice> {
        let mut news = Vec::new();
        for id in std::mem::take(&mut self.meetings.news) {
            let Some(meeting) = self.sidebar.meetings.get(&id).filter(|_| !self.is_reading(&id, focused)) else { continue };
            let Some(last) = meeting.messages.iter().rfind(|line| !line.text.is_empty()) else { continue };
            news.push(Notice {
                title: format!("Совещание закончено: {}", meeting.topic),
                text: short(&last.text),
                place: Place::Meeting(id.clone()),
            });
            self.sidebar.unread.insert(id);
        }
        news
    }

    fn due_news(&mut self, now: chrono::NaiveDateTime) -> Vec<Notice> {
        let mut news = Vec::new();
        for items in self.sidebar.todos.values_mut() {
            for item in items.iter_mut().filter(|item| item.remind.is_some_and(|remind| remind <= now)) {
                if let Some(text) = item.take_reminder(now) {
                    news.push(Notice { title: format!("Срок: {text}"), text: short(&item.title), place: Place::Tasks });
                }
            }
        }
        news
    }

    pub(super) fn tick_notices(&mut self, ctx: &egui::Context) {
        if let Some(place) = self.notices.toaster.as_mut().and_then(toast::Toaster::clicked) {
            self.open_place(ctx, place);
        }
        let focused = ctx.input(|input| input.viewport().focused) == Some(true);
        if let Some(node) = self.sidebar.selected_tree.clone().filter(|node| self.is_reading(node, focused)) {
            self.sidebar.unread.remove(&node);
        }
        if self.notices.checked.is_some_and(|checked| checked.elapsed() < CHECK) {
            return;
        }
        self.notices.checked = Some(Instant::now());
        // За сервером никто не сидит: уведомления и напоминания покажет личный компьютер.
        if self.claude.is_server() && self.in_background() {
            self.notices.known = None;
            return;
        }
        let mut news = self.news(focused);
        news.extend(self.meeting_news(focused));
        news.extend(self.due_news(chrono::Local::now().naive_local()));
        let Some(notice) = news.pop() else { return };
        // Несколько новостей сразу, например после сна компьютера, приходят одним уведомлением.
        let notice = if news.is_empty() {
            notice
        } else {
            let titles: Vec<&str> = news.iter().chain([&notice]).map(|notice| notice.title.as_str()).collect();
            Notice { title: format!("Новостей: {}", titles.len()), text: short(&titles.join(", ")), place: notice.place.clone() }
        };
        self.notices.toaster.get_or_insert_with(|| toast::Toaster::start(ctx.clone())).show(notice);
    }

    fn open_place(&mut self, ctx: &egui::Context, place: Place) {
        if self.in_background() {
            self.leave_background(ctx);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        match place {
            Place::Session(link) => self.open_session(&link),
            Place::Meeting(id) => self.select_node(&id),
            Place::Tasks => {
                self.select_node(USER_ROOT_ID);
                self.sidebar.tab = Tab::Tasks;
            }
        }
        if !self.sidebar.is_shown() {
            self.sidebar.pinned = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sidebar::state::NodeEntityKind;
    use crate::app::test_support::test_app;

    #[test]
    fn only_news_for_the_person_become_notices() {
        let (mut app, directory) = test_app("notices");
        for (id, name) in [("a", "Склад"), ("b", "Касса")] {
            app.apply_cmd(polygram_core::Command::AddObject {
                id: Some(id.to_owned()), name: name.to_owned(), kind: polygram_core::NodeKind::Process, author: None,
                at: None, parent: None, direction: None, icon: None, description: None,
            });
            let mut config = app.sidebar.node_config(id);
            config.entity = NodeEntityKind::Agent;
            app.sidebar.set_node_config(id, config);
        }
        let session = |app: &mut PolygramApp, node: &str, text: &str| {
            app.sidebar.append_widget_message_once(node, MessageRole::User, text.to_owned(), format!("ask-{text}"), Vec::new());
            app.sidebar.sessions[node].last().unwrap().id.clone()
        };
        let finish = |app: &mut PolygramApp, node: &str, session: &str, text: &str, status| {
            app.sidebar.complete_session(node, session, text.to_owned(), format!("answer-{text}"), Vec::new(), status);
        };
        let old = session(&mut app, "a", "Старое");
        finish(&mut app, "a", &old, "Старый ответ", SessionStatus::Done);
        assert!(app.news(false).is_empty(), "первая проверка молчит");

        let first = session(&mut app, "a", "Посчитай");
        assert!(app.news(false).is_empty());
        finish(&mut app, "a", &first, "**Готово**: [[План]]", SessionStatus::Done);
        let news = app.news(false);
        assert_eq!((news[0].title.as_str(), news[0].text.as_str(), news.len()), ("Новый ответ: Склад", "Готово: План", 1));
        assert!(app.sidebar.unread.contains("a") && app.news(false).is_empty());

        // Поручение отдела человека не отвлекает, а вопрос от него — отвлекает.
        let task = session(&mut app, "b", "Поручение");
        app.sidebar.link_session("b", &task, SessionLink { target_id: "a".to_owned(), session_id: first });
        app.news(false);
        finish(&mut app, "b", &task, "Сделано", SessionStatus::Done);
        assert!(app.news(false).is_empty());
        app.sidebar.finish_session("b", &task, SessionStatus::AwaitingHuman);
        assert_eq!(app.news(false)[0].title, "Ждёт тебя: Касса");

        // Открытый перед глазами чат не уведомляет.
        app.select_node("b");
        app.sidebar.pinned = true;
        app.sidebar.finish_session("b", &task, SessionStatus::Error);
        app.sidebar.sessions.get_mut("b").unwrap().last_mut().unwrap().source = None;
        assert!(app.news(true).is_empty());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn due_date_reminds_a_day_before_and_on_time() {
        let (mut app, directory) = test_app("notices_due");
        let at = |text: &str| chrono::NaiveDateTime::parse_from_str(text, "%d.%m.%Y %H:%M").unwrap();
        let item = app.sidebar.record_todo(USER_ROOT_ID, "Позвонить", "", false, None);
        item.set_due(Some(at("30.12.2026 15:00")), at("27.12.2026 10:00"));
        assert!(app.due_news(at("29.12.2026 14:59")).is_empty());
        let news = app.due_news(at("29.12.2026 15:00"));
        assert_eq!((news[0].title.as_str(), news[0].text.as_str()), ("Срок: завтра, 15:00", "Позвонить"));
        assert!(app.due_news(at("29.12.2026 15:01")).is_empty());
        assert_eq!(app.due_news(at("30.12.2026 15:00"))[0].title, "Срок: сегодня, 15:00");
        assert!(app.due_news(at("31.12.2026 15:00")).is_empty());

        // Срок на весь день напоминает утром; замороженная и сделанная задачи молчат.
        let item = &mut app.sidebar.todos.get_mut(USER_ROOT_ID).unwrap()[0];
        item.set_due(Some(at("28.12.2026 00:00")), at("27.12.2026 12:00"));
        assert_eq!(item.remind, Some(at("28.12.2026 09:00")));
        item.done = true;
        assert!(app.due_news(at("28.12.2026 09:00")).is_empty());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

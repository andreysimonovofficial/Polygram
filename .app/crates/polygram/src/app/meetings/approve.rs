//! Итог Совещания становится решением, когда его утвердили; тогда же появляются задачи.

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Line, LineKind};
use crate::app::sidebar::model::USER_ROOT_ID;
use crate::app::{mcp, persistence, PolygramApp};

const TASK: &str = "ЗАДАЧА:";

/// Задача из итога: пока его не утвердили, это только предложение.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Task {
    /// Кто делает.
    pub node: String,
    pub name: String,
    pub title: String,
    /// Срок словами ведущего; пусто — срока никто не назвал.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub due: String,
}

/// Как ведущий записывает задачи.
pub(super) fn rules(people: &[(String, String)]) -> String {
    let people: Vec<String> = people.iter().map(|(id, name)| format!("#{id} «{name}»")).collect();
    format!(
        " Перед этим вопросом запиши поручения, каждое отдельной строкой ровно так: \
         «{TASK} #номер | что сделать | срок». По этим строкам Polygram раздаёт работу после утверждения: сказанное только словами \
         никто не получит. Нужна строка на каждое «кто что делает», в том числе человеку, если ждём его слова или числа. \
         Без строк итог бывает, только когда делать никому ничего не нужно. Исполнители: {}. Срок — дата вида 2027-01-15 и только если его назвали в разговоре, \
         иначе оставь место пустым. Сегодня {}.",
        people.join(", "),
        chrono::Local::now().format("%Y-%m-%d"),
    )
}

pub(super) fn is_task_line(line: &str) -> bool {
    let line = line.trim().trim_start_matches(['-', '*', '`', '«', ' ']).to_uppercase();
    line.starts_with(TASK)
}

/// Слова итога отдельно, задачи отдельно. Задача без известного исполнителя достаётся человеку.
pub(super) fn split(text: &str, people: &[(String, String)], user: &str) -> (String, Vec<Task>) {
    let mut tasks: Vec<Task> = Vec::new();
    for line in text.lines().filter(|line| is_task_line(line)) {
        let Some((_, rest)) = line.split_once(':') else { continue };
        let mut parts = rest.split('|').map(|part| part.trim().trim_matches(['*', '`', '«', '»']).trim());
        let who = parts.next().unwrap_or_default().trim_start_matches('#');
        let title = parts.next().unwrap_or_default().to_owned();
        if title.is_empty() {
            continue;
        }
        let known = people.iter().find(|(id, name)| id == who || name.to_lowercase() == who.to_lowercase());
        let (node, name) = known.cloned().unwrap_or_else(|| (USER_ROOT_ID.to_owned(), user.to_owned()));
        tasks.push(Task { node, name, title, due: parts.next().unwrap_or_default().to_owned() });
    }
    let words: Vec<&str> = text.lines().filter(|line| !is_task_line(line)).collect();
    (words.join("\n").trim().to_owned(), tasks)
}

impl super::Meeting {
    /// Последний итог, который ещё не утвердили и после которого разговор не пошёл дальше.
    pub(crate) fn proposal(&self) -> Option<&Line> {
        self.messages.last().filter(|line| line.kind == LineKind::Summary && line.approved.is_empty())
    }
}

impl PolygramApp {
    /// Исполнители, которым ведущий может дать задачу.
    pub(super) fn workers(&self, people: &[String]) -> Vec<(String, String)> {
        let user = USER_ROOT_ID.to_owned();
        people.iter().chain([&user]).filter_map(|id| Some((id.clone(), self.person_name(id)?))).collect()
    }

    /// Ведущий на автопилоте утверждает итог сам: ближайший автопилот важнее общего.
    pub(super) fn approves_alone(&self, chair: &str) -> Option<String> {
        let link = self.sidebar.node_config(chair).claude;
        let own = link.enabled && link.autopilot;
        let name = if own { self.person_name(chair) } else { self.poly_autopilot().then(|| "Поли".to_owned()) };
        name.map(|name| format!("{name} на автопилоте"))
    }

    /// Утверждает итог и раздаёт задачи. Второй раз тот же итог ничего не создаёт.
    pub(crate) fn approve_summary(&mut self, id: &str, line: &str, who: &str) -> Result<(), String> {
        let meeting = self.sidebar.meetings.get_mut(id).ok_or("Совещания больше нет.")?;
        let topic = meeting.topic.clone();
        let line = meeting.messages.iter_mut().find(|known| known.id == line && known.kind == LineKind::Summary).ok_or("Итога больше нет.")?;
        if !line.approved.is_empty() {
            return Ok(());
        }
        line.approved = who.to_owned();
        let (tasks, basis) = (line.tasks.clone(), line.text.clone());
        let mut failed = Vec::new();
        for task in &tasks {
            // Исполнителя могли удалить, пока итог ждал: задача не теряется.
            let node = if self.person_name(&task.node).is_some() { task.node.as_str() } else { USER_ROOT_ID };
            let mut params = json!({ "object_id": node, "title": task.title, "text": format!("Из совещания «{topic}»") });
            if !task.due.is_empty() {
                params["due"] = json!(task.due);
            }
            let mut saved = mcp::commands::fix_task(self, &params);
            if saved.is_err() && !task.due.is_empty() {
                params["text"] = json!(format!("Из совещания «{topic}». Срок: {}", task.due));
                params.as_object_mut().and_then(|fields| fields.remove("due"));
                saved = mcp::commands::fix_task(self, &params);
            }
            if let Err(error) = saved {
                failed.push(format!("«{}»: {error}", task.title));
            }
        }
        self.note(who, format!("Утверждён итог совещания «{topic}», задач: {}", tasks.len()), "", &basis.chars().take(300).collect::<String>());
        persistence::save_now(self);
        if failed.is_empty() { Ok(()) } else { Err(format!("Не все задачи записаны: {}", failed.join("; "))) }
    }
}

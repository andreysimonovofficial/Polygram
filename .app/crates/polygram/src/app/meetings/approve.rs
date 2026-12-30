//! Итог Совещания становится решением, когда его утвердили.

use super::{Line, LineKind};
use crate::app::{persistence, PolygramApp};

impl super::Meeting {
    /// Последний итог, который ещё не утвердили и после которого разговор не пошёл дальше.
    pub(crate) fn proposal(&self) -> Option<&Line> {
        self.messages
            .last()
            .filter(|line| line.kind == LineKind::Summary && line.approved.is_empty())
    }
}

impl PolygramApp {
    /// Ведущий на автопилоте утверждает итог сам: ближайший автопилот важнее общего.
    pub(super) fn approves_alone(&self, chair: &str) -> Option<String> {
        let link = self.sidebar.node_config(chair).claude;
        let own = link.enabled && link.autopilot;
        let name = if own {
            self.person_name(chair)
        } else {
            self.poly_autopilot().then(|| "Поли".to_owned())
        };
        name.map(|name| format!("{name} на автопилоте"))
    }

    /// Утверждает итог. Второй раз тот же итог ничего не меняет.
    pub(crate) fn approve_summary(
        &mut self,
        id: &str,
        line: &str,
        who: &str,
    ) -> Result<(), String> {
        let meeting = self
            .sidebar
            .meetings
            .get_mut(id)
            .ok_or("Совещания больше нет.")?;
        let topic = meeting.topic.clone();
        let line = meeting
            .messages
            .iter_mut()
            .find(|known| known.id == line && known.kind == LineKind::Summary)
            .ok_or("Итога больше нет.")?;
        if !line.approved.is_empty() {
            return Ok(());
        }
        line.approved = who.to_owned();
        let basis: String = line.text.chars().take(300).collect();
        self.note(
            who,
            format!("Утверждён итог совещания «{topic}»"),
            "",
            &basis,
        );
        persistence::save_now(self);
        Ok(())
    }
}

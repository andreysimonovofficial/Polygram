//! Порядок заметок и поиск.

use super::*;

impl Notes {
    /// Порядок задаёт человек: найденное и список по дням не перетаскивают.
    pub(in super::super) fn movable(&self) -> bool {
        !self.by_day && self.query.trim().is_empty()
    }

    /// Вкладка заметок узла всегда в порядке человека, пока нет поиска.
    pub(in super::super) fn movable_in_section(&self) -> bool {
        self.query.trim().is_empty()
    }

    /// Ставит заметку над строкой `at` списка `ids`; `at` за последней строкой — в самый низ.
    pub(in super::super) fn put(&mut self, id: &str, ids: &[String], at: usize) {
        const STEP: i64 = 1_000_000;
        if !self.items.contains_key(id) || ids.get(at).is_some_and(|there| there == id) {
            return;
        }
        let now = |notes: &Self, id: &String| notes.items.get(id).map(|note| height(id, note));
        let (above, below) = ids.split_at(at.min(ids.len()));
        let above: Vec<&String> = above.iter().filter(|other| *other != id).collect();
        let upper = above.last().and_then(|other| now(self, other));
        let lower = below
            .iter()
            .find(|other| *other != id)
            .and_then(|other| now(self, other));
        let mut place = match (upper, lower) {
            (Some(upper), Some(lower)) if upper - lower > 1 => lower + (upper - lower) / 2,
            (_, Some(lower)) => lower + STEP,
            (Some(upper), None) => upper - STEP,
            (None, None) => return,
        };
        self.set_place(id, place);
        // Между соседями не осталось места: верхние немного поднимаются.
        for other in above.into_iter().rev() {
            if now(self, other).is_none_or(|height| height > place) {
                break;
            }
            place += STEP;
            self.set_place(other, place);
        }
    }

    pub(super) fn set_place(&mut self, id: &str, place: i64) {
        if let Some(note) = self.items.get_mut(id) {
            Arc::make_mut(note).place = place;
            self.revision += 1;
        }
    }

    /// Заметки узла и те, где он отмечен; у «Я» — всей карты: в порядке человека, а в поиске и по дням — недавно изменённые.
    /// `marks` — номера, под которыми отмечают узел.
    pub(in super::super) fn list(&mut self, owner: &str, marks: &[String]) -> &[String] {
        self.list_filtered(owner, marks, None)
    }

    /// Заметки выбранной вкладки узла: свои (`Own`) или где узел отмечен через `@` (`Mentions`).
    pub(in super::super) fn list_section(
        &mut self,
        owner: &str,
        marks: &[String],
        section: NotesSection,
    ) -> &[String] {
        self.list_filtered(owner, marks, Some(section))
    }

    fn list_filtered(
        &mut self,
        owner: &str,
        marks: &[String],
        section: Option<NotesSection>,
    ) -> &[String] {
        let key = (
            self.revision,
            self.by_day,
            owner.to_owned(),
            self.query.trim().to_lowercase(),
            marks.to_vec(),
            section,
        );
        if self.found.as_ref().is_none_or(|(known, _)| *known != key) {
            let marked: HashSet<String> = match section {
                Some(NotesSection::Own) => HashSet::new(),
                _ => {
                    let index = self.marked();
                    marks
                        .iter()
                        .filter_map(|mark| index.get(mark))
                        .flatten()
                        .cloned()
                        .collect()
                }
            };
            let mut ids = self.search_by(&key.3, |id, note| match section {
                Some(NotesSection::Own) => note.owner == owner,
                Some(NotesSection::Mentions) => marked.contains(id),
                None => owner == USER_ROOT_ID || note.owner == owner || marked.contains(id),
            });
            let ordered = if section.is_some() {
                self.movable_in_section()
            } else {
                self.movable()
            };
            if ordered {
                ids.sort_by_cached_key(|id| {
                    std::cmp::Reverse((height(id, &self.items[id]), id.clone()))
                });
            }
            self.found = Some((key, ids));
        }
        self.found.as_ref().map_or(&[], |(_, ids)| ids)
    }

    pub fn search(&self, query: &str, allowed: impl Fn(&Note) -> bool) -> Vec<String> {
        self.search_by(query, |_, note| allowed(note))
    }

    pub(super) fn search_by(
        &self,
        query: &str,
        allowed: impl Fn(&str, &Note) -> bool,
    ) -> Vec<String> {
        let query = query.trim().to_lowercase();
        let mut found: Vec<_> = self
            .items
            .iter()
            .filter(|(id, note)| allowed(id, note))
            .filter_map(|(id, note)| {
                let by_title = note.title.to_lowercase().contains(&query);
                (by_title || note.text.to_lowercase().contains(&query)).then_some((
                    by_title,
                    note.changed,
                    id,
                ))
            })
            .collect();
        found.sort_by(|left, right| {
            (right.0, right.1)
                .cmp(&(left.0, left.1))
                .then(left.2.cmp(right.2))
        });
        found.into_iter().map(|(_, _, id)| id.clone()).collect()
    }
}

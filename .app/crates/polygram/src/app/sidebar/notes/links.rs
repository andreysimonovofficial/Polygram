//! Ссылки между заметками и переименование.

use super::*;

pub(in super::super) fn clean_title(title: &str) -> String {
    let title = title.replace(['[', ']', '|', '\n', '\r'], " ");
    if title.trim().is_empty() {
        UNTITLED.to_owned()
    } else {
        title.trim().to_owned()
    }
}

/// Содержимое каждой ссылки `[[…]]`.
pub(super) fn link_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("[[").map(|at| from + at + 2) {
        let Some(length) = text[start..].find("]]") else {
            break;
        };
        if !text[start..start + length].contains('\n') {
            ranges.push(start..start + length);
        }
        from = start + length;
    }
    ranges
}

/// Папка и название из `папка/Название.md#раздел|подпись`.
pub(super) fn split_link(link: &str) -> (&str, &str) {
    let path = link.split(['|', '#']).next().unwrap_or_default().trim();
    let path = path.strip_suffix(".md").unwrap_or(path);
    path.rsplit_once(['/', '\\']).unwrap_or(("", path))
}

/// Подпись ссылки в тексте.
pub(in super::super) fn link_label(link: &str) -> &str {
    match link.split_once('|') {
        Some((_, label)) if !label.trim().is_empty() => label.trim(),
        _ => split_link(link).1,
    }
}

impl Notes {
    /// Узел или показатель переименовали: в заметках его отметка называется так же.
    pub fn rename_mentions(&mut self, mark: &str, name: &str) {
        for id in self.marked().get(mark).cloned().unwrap_or_default() {
            if let Some(text) = self
                .get(&id)
                .and_then(|note| note_orders::rename(&note.text, mark, name))
            {
                self.write(&id, text);
            }
        }
    }

    /// Из одноимённых заметок ближе та, чья папка указана в ссылке, затем заметка того же узла и папки.
    pub(super) fn resolve(&self, link: &str, from: Option<&Note>) -> Option<String> {
        let (folder, name) = split_link(link);
        let folder = folder.replace('\\', "/").to_lowercase();
        let same = self.index.titles.get(&name.to_lowercase())?;
        same.iter()
            .filter_map(|id| Some((id, self.items.get(id)?)))
            .max_by_key(|(_, note)| {
                (
                    !folder.is_empty() && note.folder.to_lowercase().ends_with(&folder),
                    from.is_some_and(|from| from.owner == note.owner),
                    from.is_some_and(|from| from.folder == note.folder),
                )
            })
            .map(|(id, _)| id.clone())
    }

    /// Заметка, на которую ведёт `[[ссылка]]`.
    pub fn find(&mut self, link: &str, from: Option<&str>) -> Option<String> {
        self.refresh();
        self.resolve(link, from.and_then(|id| self.get(id)))
    }

    pub fn linked_from(&mut self, id: &str) -> Vec<String> {
        self.refresh();
        self.index.linked_from.get(id).cloned().unwrap_or_default()
    }

    /// Меняет название вместе со ссылками на заметку.
    pub fn rename(&mut self, id: &str, title: &str) {
        let title = clean_title(title);
        let Some(note) = self.get(id) else { return };
        if note.title == title {
            return;
        }
        let name = title.replace('#', " ");
        for source in self.linked_from(id) {
            let Some(note) = self.get(&source) else {
                continue;
            };
            let mut text = note.text.clone();
            for range in link_ranges(&note.text).into_iter().rev() {
                let link = &note.text[range.clone()];
                if self.resolve(link, Some(note)).as_deref() != Some(id) {
                    continue;
                }
                let old = split_link(link).1;
                let start = range.start + (old.as_ptr() as usize - link.as_ptr() as usize);
                text.replace_range(start..start + old.len(), &name);
            }
            self.rewrite(&source, text);
        }
        if let Some(note) = self.items.get_mut(id) {
            Arc::make_mut(note).title = title;
            self.revision += 1;
        }
    }
}

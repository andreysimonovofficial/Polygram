//! Приём результата: чем он подтверждён и кто его принял.
//!
//! Решение описано в `docs/DECISIONS/ADR-024-result-acceptance.md`.

use polygram_core::{Direction, EntryIx};

use super::sidebar::model::AGENT_ROOT_ID;
use super::sidebar::state::{ChatWidget, SidebarMessage};
use super::PolygramApp;

pub(crate) const NO_EVIDENCE: &str =
    "Нет доказательства. Добавьте в ответ ссылку или путь к готовому файлу в обратных кавычках: \
    без файла, ссылки или данных сервиса результат не засчитывается.";

impl PolygramApp {
    /// Кто принимает работу Процесса без человека: ближайший Отдел на автопилоте, а выше всех — Поли.
    /// `None` — автопилота нет, и результат ждёт человека.
    pub(crate) fn accepts_alone(&self, process_id: &str) -> Option<String> {
        let parent = |id: &str| {
            self.canvas
                .objects
                .iter()
                .find(|object| object.id == id)
                .and_then(|object| object.parent.clone())
        };
        let above = std::iter::successors(parent(process_id), |id| parent(id))
            .take(self.canvas.objects.len());
        let department = above.into_iter().find(|id| {
            let link = self.sidebar.node_config(id).claude;
            link.enabled && link.autopilot
        });
        department
            .and_then(|id| {
                self.person_name(&id)
                    .map(|name| format!("Отдел «{name}» на автопилоте"))
            })
            .or_else(|| {
                self.poly_autopilot()
                    .then(|| "Поли на автопилоте".to_owned())
            })
    }

    pub(crate) fn poly_autopilot(&self) -> bool {
        self.sidebar.node_config(AGENT_ROOT_ID).claude.autopilot
    }

    /// Файл или ссылка в ответе либо сервис, который сам присылает показатель Результата.
    pub(crate) fn evidence(&self, process_id: &str, message: &SidebarMessage) -> Option<String> {
        let file = message.widgets.iter().find_map(|widget| match widget {
            ChatWidget::File { path, .. } | ChatWidget::Image { path, .. } => Some(path),
            ChatWidget::Comparison { after_path, .. } => Some(after_path),
            _ => None,
        });
        file.cloned().or_else(|| link(&message.text)).or_else(|| {
            let process = self
                .canvas
                .objects
                .iter()
                .find(|object| object.id == process_id)?;
            process
                .results
                .iter()
                .find_map(|entry| self.bound_service(process_id, EntryIx(entry.ix)))
                .map(|(service, _)| format!("данные «{service}»"))
        })
    }

    /// Сервис, привязанный к показателю, и время, когда он последний раз ответил.
    fn bound_service(
        &self,
        object: &str,
        entry: EntryIx,
    ) -> Option<(String, chrono::DateTime<chrono::Utc>)> {
        let id = &self.engine.hierarchy().object_metric(entry).ext_id;
        self.sources
            .registry()
            .sources()
            .iter()
            .filter(|source| source.enabled && !source.deleted)
            .find_map(|source| {
                let bound = source.metrics.iter().any(|metric| {
                    metric
                        .bindings
                        .iter()
                        .any(|binding| binding.object == object && binding.entry == *id)
                });
                bound
                    .then(|| {
                        source
                            .last_sync
                            .map(|at| (super::sources::window::source_name(source), at))
                    })
                    .flatten()
            })
    }

    /// Откуда взято число и когда: по этим словам Отдел отличает свежие данные от старых.
    pub(crate) fn origin_text(&self, object: &str, entry: EntryIx) -> String {
        let time = |at: chrono::DateTime<chrono::Utc>| {
            at.with_timezone(&chrono::Local)
                .format("%d.%m.%Y %H:%M")
                .to_string()
        };
        if let Some((service, at)) = self.bound_service(object, entry) {
            return format!("источник: «{service}», {}", time(at));
        }
        let metadata = self.engine.hierarchy().object_metric(entry);
        if !metadata.formula.is_empty() {
            return "считается по формуле".to_owned();
        }
        match self.history.origin(object, &metadata.ext_id) {
            Some(origin) if origin.basis.is_empty() => format!(
                "записал: {}, {}, без доказательства",
                origin.who,
                time(origin.at)
            ),
            Some(origin) => format!(
                "записал: {}, {}, доказательство: {}",
                origin.who,
                time(origin.at),
                origin.basis
            ),
            None => "источник и дата неизвестны".to_owned(),
        }
    }
}

/// Первая настоящая ссылка в тексте.
pub(crate) fn link(text: &str) -> Option<String> {
    text.split(|letter: char| letter.is_whitespace() || "()<>[]`\"«»".contains(letter))
        .find_map(|word| {
            let address = word
                .strip_prefix("https://")
                .or_else(|| word.strip_prefix("http://"))?;
            let host = address.split(['/', '?', '#']).next()?;
            let real = host.contains('.')
                && !host.starts_with('.')
                && !host.ends_with('.')
                && !host.starts_with("example.");
            real.then(|| word.trim_end_matches(['.', ',', ';', ':', '!']).to_owned())
        })
}

#[cfg(test)]
mod tests {
    use super::link;

    #[test]
    fn only_a_real_address_is_a_link() {
        assert_eq!(
            link("Пост вышел: [тут](https://t.me/polygram/5)."),
            Some("https://t.me/polygram/5".to_owned())
        );
        assert_eq!(
            link("Смотрите https://polygram.id/blog, готово"),
            Some("https://polygram.id/blog".to_owned())
        );
        for text in [
            "Готово",
            "https://",
            "https://localhost",
            "http://example.com/a",
            "polygram.id",
        ] {
            assert_eq!(link(text), None, "{text}");
        }
    }
}

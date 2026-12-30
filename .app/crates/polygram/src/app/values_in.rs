//! Значения из подключений приходят в показатели карты.

use super::*;

impl PolygramApp {
    /// Обрабатывает ответы источников и применяет значения к привязанным показателям.
    pub(super) fn tick_sources(&mut self) {
        self.tick_finder();
        // Открытые источники опрашивает сервер, а источники с ключом — компьютер, где ключ введён.
        let updates = self.sources.tick(self.claude.server_refreshes_sources());
        let mut services: std::collections::BTreeMap<String, Vec<_>> = std::collections::BTreeMap::new();
        for update in updates {
            services.entry(update.source.clone()).or_default().push(update);
        }
        for (id, updates) in services {
            let name = self.sources.registry().get(&id).map(sources::window::source_name).unwrap_or_default();
            self.apply_updates(&name, updates);
        }
    }

    pub(super) fn apply_updates(&mut self, service: &str, updates: Vec<sources::model::BoundValueUpdate>) {
        let mut commands = Vec::new();
        for update in updates {
            let result = self.engine.find_entry_in_direction(
                &update.object,
                &update.entry,
                Direction::Result,
            );
            let request = self.engine.find_entry_in_direction(
                &update.object,
                &update.entry,
                Direction::Request,
            );
            let resolved = match (result, request) {
                (Ok(result), Err(_)) => Some((result.1, Direction::Result)),
                (Err(_), Ok(request)) => Some((request.1, Direction::Request)),
                _ => self
                    .engine
                    .find_entry(&update.object, &update.entry)
                    .ok()
                    .map(|(_, entry)| {
                        let direction = self.engine.hierarchy().object_metric(entry).direction;
                        (entry, direction)
                    }),
            };
            let Some((entry_ix, direction)) = resolved else {
                continue;
            };
            let entry = self.engine.hierarchy().object_metric(entry_ix);
            let definition = self.engine.hierarchy().metric_def(entry.metric_def);
            let value = sources::model::coerce_metric_value(&update.value, definition.kind);
            let current = if entry.direction == Direction::Result {
                &self.engine.values().value[entry_ix.idx()]
            } else {
                &self.engine.values().given[entry_ix.idx()]
            };
            if *current == value {
                continue;
            }
            commands.push(if entry.direction == Direction::Result {
                Command::SetValue {
                    object: update.object,
                    entry: update.entry,
                    value,
                }
            } else {
                // Сервис говорит, сколько уже есть. Сколько нужно, решает человек.
                Command::SetSupplied {
                    object: update.object,
                    entry: update.entry,
                    value,
                }
            });
        }
        if !commands.is_empty() {
            self.record_user();
            self.apply_batch(commands);
            self.record_service(service);
        }
    }
}

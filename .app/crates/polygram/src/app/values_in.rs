//! Значения из подключений приходят в показатели карты.

use super::*;

impl PolygramApp {
    /// Обрабатывает ответы источников и применяет значения к привязанным показателям.
    pub(super) fn tick_sources(&mut self) {
        self.tick_finder();
        // Открытые источники опрашивает сервер, а источники с ключом — компьютер, где ключ введён.
        let updates = self.sources.tick(self.claude.server_refreshes_sources());
        let mut services: std::collections::BTreeMap<String, Vec<_>> =
            std::collections::BTreeMap::new();
        for update in updates {
            services
                .entry(update.source.clone())
                .or_default()
                .push(update);
        }
        for (id, updates) in services {
            let name = self
                .sources
                .registry()
                .get(&id)
                .map(sources::window::source_name)
                .unwrap_or_default();
            self.apply_updates(&name, updates);
        }
    }

    pub(super) fn apply_updates(
        &mut self,
        service: &str,
        updates: Vec<sources::model::BoundValueUpdate>,
    ) {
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

    /// Привязывает число сервиса к показателю. Доллары с гривнами не путает: разные единицы сводит формула.
    pub(crate) fn bind_service_value(
        &mut self,
        source: &str,
        metric: &str,
        binding: sources::model::MetricBinding,
    ) -> Result<(), String> {
        let found = self
            .sources
            .registry()
            .get(source)
            .and_then(|source| source.metrics.iter().find(|known| known.id == metric));
        let unit = found
            .ok_or("Сервис больше не присылает это число")?
            .unit
            .trim()
            .to_owned();
        let (_, entry) = self
            .engine
            .find_entry(&binding.object, &binding.entry)
            .map_err(|error| error.to_string())?;
        let hierarchy = self.engine.hierarchy();
        let definition = hierarchy.metric_def(hierarchy.object_metric(entry).metric_def);
        if definition.kind == polygram_core::MetricKind::Number && !unit.is_empty() {
            let own = definition.unit.trim();
            if own.is_empty() {
                let metric_def = definition.ext_id.clone();
                self.apply_batch(vec![Command::SetMetricDefUnit { metric_def, unit }]);
            } else if own.trim_end_matches('.') != unit.trim_end_matches('.') {
                return Err(format!(
                    "Сервис присылает «{unit}», а показатель считается в «{own}». Покажите это число отдельным показателем в «{unit}», а здесь поставьте формулу, например «Баланс карты / Курс доллара»."
                ));
            }
        }
        self.sources.unbind(&binding);
        self.sources.add_binding(source, metric, binding);
        Ok(())
    }
}

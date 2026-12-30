//! Список подключений и их ключей.

use super::*;

/// Ключ, который можно взять в несколько подключений.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceKey {
    pub id: String,
    pub name: String,
    pub service: String,
}

/// Реестр источников. Содержит только сохраняемые данные, без сетевых worker-ов.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SourceRegistry {
    pub(super) sources: Vec<SourceConfig>,
    /// Названия ключей этого компьютера; сами ключи лежат в хранилище Windows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) keys: Vec<SourceKey>,
    #[serde(skip)]
    pub(super) revision: u64,
}

impl SourceRegistry {
    /// Подключения API в порядке их добавления, включая отключённые записи истории.
    pub fn sources(&self) -> &[SourceConfig] {
        &self.sources
    }

    pub fn keys(&self) -> &[SourceKey] {
        &self.keys
    }

    /// Запоминает ключ под понятным названием. Известный ключ названия не меняет.
    pub fn name_key(&mut self, id: &str, service: Service) {
        if self.keys.iter().any(|key| key.id == id) {
            return;
        }
        let same = self
            .keys
            .iter()
            .filter(|key| key.service == service.code())
            .count();
        let name = |number: usize| {
            if number == 0 {
                format!("Ключ {}", service.name())
            } else {
                format!("Ключ {} {}", service.name(), number + 1)
            }
        };
        let number = (same..)
            .find(|number| self.keys.iter().all(|key| key.name != name(*number)))
            .unwrap_or(same);
        self.keys.push(SourceKey {
            id: id.to_owned(),
            name: name(number),
            service: service.code().to_owned(),
        });
        self.bump();
    }

    pub fn remove_key(&mut self, id: &str) {
        self.keys.retain(|key| key.id != id);
        self.bump();
    }

    pub(super) fn references(&self) -> impl Iterator<Item = &String> {
        let used = self
            .sources
            .iter()
            .filter(|source| !matches!(source.auth_mode, AuthMode::None | AuthMode::OAuth2Refresh));
        self.keys
            .iter()
            .map(|key| &key.id)
            .chain(used.map(|source| &source.auth_secret_ref))
            .filter(|reference| !reference.is_empty())
    }

    pub(crate) fn key_references(&self) -> std::collections::BTreeSet<String> {
        self.references().cloned().collect()
    }

    pub(crate) fn has_key_references(&self) -> bool {
        self.references().next().is_some()
    }

    pub(crate) fn migrate_legacy_secrets(&mut self) {
        for source in &mut self.sources {
            if source.auth_token.trim().is_empty() || !source.auth_secret_ref.is_empty() {
                continue;
            }
            let secret_ref = format!("source:{}", source.id);
            match crate::app::voice::key_store::save_source_secret(&secret_ref, &source.auth_token)
            {
                Ok(()) => {
                    source.auth_secret_ref = secret_ref;
                    source.auth_token.clear();
                }
                Err(error) => {
                    let message = format!(
                        "Не удалось перенести старый секрет подключения в системное хранилище: {error}"
                    );
                    eprintln!("{message}");
                    source.last_error = Some(message);
                }
            }
        }
    }

    /// Монотонный номер изменения для автосохранения.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Найти источник по идентификатору.
    pub fn get(&self, source_id: &str) -> Option<&SourceConfig> {
        self.sources.iter().find(|source| source.id == source_id)
    }

    /// Добавить новый источник.
    pub fn add_source(&mut self, source: SourceConfig) {
        self.sources.push(source);
        self.bump();
    }

    /// Заменить настройки существующего источника, сохранив его идентификатор.
    pub fn update_source(&mut self, source: SourceConfig) {
        if let Some(existing) = self.sources.iter_mut().find(|item| item.id == source.id) {
            *existing = source;
            self.bump();
        }
    }

    /// Отметить начало запроса, чтобы периодический планировщик не дублировал работу.
    pub fn mark_attempt(&mut self, source_id: &str) {
        if let Some(source) = self.sources.iter_mut().find(|item| item.id == source_id) {
            source.last_attempt = Some(Utc::now());
            source.last_error = None;
            self.bump();
        }
    }

    /// Применить ответ worker-а и вернуть значения для привязанных показателей карты.
    pub fn apply_outcome(&mut self, outcome: FetchOutcome) -> Vec<BoundValueUpdate> {
        let updates = match outcome {
            FetchOutcome::Success {
                source_id,
                purpose,
                metrics,
            } => {
                let allow_new = purpose != FetchPurpose::Refresh;
                self.sources
                    .iter_mut()
                    .find(|source| source.id == source_id)
                    .map(|source| source.apply_fetch(&metrics, allow_new, Utc::now()))
                    .unwrap_or_default()
            }
            FetchOutcome::Failure {
                source_id, error, ..
            } => {
                if let Some(source) = self.sources.iter_mut().find(|item| item.id == source_id) {
                    source.last_error = Some(error);
                }
                Vec::new()
            }
        };
        self.bump();
        updates
    }

    /// Мягкое удаление: связи отключаются, а значения и история остаются.
    pub fn set_deleted(&mut self, source_id: &str, deleted: bool) {
        if let Some(source) = self.sources.iter_mut().find(|item| item.id == source_id) {
            source.deleted = deleted;
            source.enabled = !deleted;
            self.bump();
        }
    }

    /// Удалить подключение из реестра вместе с его значениями и историей.
    pub fn remove_source(&mut self, source_id: &str) -> bool {
        let Some(source_ix) = self
            .sources
            .iter()
            .position(|source| source.id == source_id)
        else {
            return false;
        };
        self.sources.remove(source_ix);
        self.bump();
        true
    }

    /// Добавить привязку внешнего показателя к показателю Polygram.
    pub fn add_binding(&mut self, source_id: &str, metric_id: &str, binding: MetricBinding) {
        if let Some(metric) = self
            .sources
            .iter_mut()
            .find(|source| source.id == source_id)
            .and_then(|source| {
                source
                    .metrics
                    .iter_mut()
                    .find(|metric| metric.id == metric_id)
            })
        {
            if !metric.bindings.contains(&binding) {
                metric.bindings.push(binding);
                self.bump();
            }
        }
    }

    /// Убрать одну привязку, не удаляя внешнее значение и его историю.
    pub fn remove_binding(&mut self, source_id: &str, metric_id: &str, binding: &MetricBinding) {
        if let Some(metric) = self
            .sources
            .iter_mut()
            .find(|source| source.id == source_id)
            .and_then(|source| {
                source
                    .metrics
                    .iter_mut()
                    .find(|metric| metric.id == metric_id)
            })
        {
            metric.bindings.retain(|item| item != binding);
            self.bump();
        }
    }

    pub(super) fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

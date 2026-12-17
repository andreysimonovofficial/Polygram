//! Запросы к иерархии производства, требованиям и наследуемой паузе.

use std::collections::BTreeSet;

use crate::app::PolygramApp;

impl PolygramApp {
    pub(super) fn production_processes(&self, object_id: &str) -> Vec<String> {
        self.production
            .data
            .bindings
            .keys()
            .filter(|process_id| {
                if process_id.as_str() == object_id {
                    return true;
                }
                let mut current = self
                    .canvas
                    .objects
                    .iter()
                    .find(|object| &object.id == *process_id)
                    .and_then(|object| object.parent.clone());
                let mut visited = BTreeSet::new();
                while let Some(id) = current {
                    if id == object_id {
                        return true;
                    }
                    if !visited.insert(id.clone()) {
                        break;
                    }
                    current = self
                        .canvas
                        .objects
                        .iter()
                        .find(|object| object.id == id)
                        .and_then(|object| object.parent.clone());
                }
                false
            })
            .cloned()
            .collect()
    }

    pub(super) fn enterprise_requirements(&self, object_id: &str) -> Vec<String> {
        let mut missing = Vec::new();
        let enterprise_id = self
            .production_processes(object_id)
            .first()
            .and_then(|process_id| {
                self.production
                    .data
                    .bindings
                    .get(process_id)
                    .map(|binding| binding.enterprise_id.clone())
            })
            .unwrap_or_else(|| object_id.to_owned());
        if !self
            .production
            .data
            .output_roots
            .contains_key(&enterprise_id)
        {
            missing.push("папка результатов".to_owned());
        }
        let config = self.voice.image_config();
        missing.extend(config.missing_requirements());
        missing
    }

    pub(super) fn is_object_paused_by_ancestor(&self, object_id: &str) -> bool {
        let mut current = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == object_id)
            .and_then(|object| object.parent.clone());
        let mut visited = BTreeSet::new();
        while let Some(id) = current {
            if !visited.insert(id.clone()) {
                break;
            }
            if self.production.data.paused.contains(&id) {
                return true;
            }
            current = self
                .canvas
                .objects
                .iter()
                .find(|object| object.id == id)
                .and_then(|object| object.parent.clone());
        }
        false
    }

    pub(crate) fn is_object_paused(&self, object_id: &str) -> bool {
        self.production.data.paused.contains(object_id)
            || self.is_object_paused_by_ancestor(object_id)
    }
}

use crate::app::sources::model::SourceConfig;

pub(crate) fn source_name(source: &SourceConfig) -> String {
    if source.name.trim().is_empty() {
        "Без названия".to_owned()
    } else {
        source.name.clone()
    }
}

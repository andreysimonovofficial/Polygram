use crate::app::log::LogCategory;
use crate::app::PolygramApp;

pub(super) fn log_open(app: &mut PolygramApp) {
    if !app.menu.just_opened {
        return;
    }
    if let Some(metric) = app.menu.metric.clone() {
        app.log_event(
            LogCategory::Ui,
            "context_menu_open",
            Some(&metric.entry_id),
            format!(
                "Контекстное меню открыто для показателя {}",
                metric.entry_id
            ),
            None,
            None,
            true,
        );
    } else if let Some(object_id) = app.menu.object.clone() {
        app.log_event(
            LogCategory::Ui,
            "context_menu_open",
            Some(&object_id),
            format!("Контекстное меню открыто для объекта {}", object_id),
            None,
            None,
            true,
        );
    } else {
        app.log_event(
            LogCategory::Ui,
            "context_menu_open",
            None,
            "Контекстное меню открыто на пустом месте холста".to_owned(),
            None,
            None,
            true,
        );
    }
}

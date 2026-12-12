use crate::app::PolygramApp;

pub(super) fn complete_pending_binding(app: &mut PolygramApp, source_id: &str, metric_id: &str) {
    let source_is_active = app.sources.registry().get(source_id).is_some_and(|source| {
        source.enabled
            && !source.deleted
            && source.metrics.iter().any(|metric| metric.id == metric_id)
    });
    if let Some(binding) = app.sources.ui.pending_binding.take() {
        if source_is_active
            && app
                .engine
                .find_entry(&binding.object, &binding.entry)
                .is_ok()
        {
            app.sources.add_binding(source_id, metric_id, binding);
            app.sources.refresh_source(source_id, false);
        }
    }
    app.sources.ui.binding_search.clear();
}

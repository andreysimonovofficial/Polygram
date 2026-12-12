use crate::app::PolygramApp;

pub(super) fn ensure_selection(app: &mut PolygramApp) {
    let sources = app.sources.registry().sources();
    let valid = app
        .sources
        .ui
        .view
        .selected_source
        .as_ref()
        .map(|id| sources.iter().any(|source| source.id == *id))
        .unwrap_or(false);
    if !valid {
        app.sources.ui.view.selected_source = sources.first().map(|source| source.id.clone());
        app.sources.ui.view.selected_metric = None;
    }
}

//! Панель следует за живой картой.

use super::*;

/// Синхронизировать выбор и удалить ссылки на исчезнувшие объекты после restore/удаления.
pub(super) fn sync_with_live_map(app: &mut PolygramApp, published: &Published) {
    let live_objects: BTreeSet<&str> = published
        .geometry
        .objects
        .iter()
        .filter(|object| matches!(object.kind, NodeKind::Department | NodeKind::Process))
        .map(|object| object.id.as_str())
        .collect();

    if app.runs.retain_live(&live_objects) {
        persistence::save_now(app);
    }
    app.sidebar.expanded.retain(|id| {
        model::is_root_id(id)
            || id == tree::MEETINGS
            || id == tree::ARCHIVE
            || live_objects.contains(id.as_str())
    });
    app.sidebar
        .chats
        .retain(|id, _| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .sessions
        .retain(|id, _| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .viewed_sessions
        .retain(|id, _| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .node_configs
        .retain(|id, _| live_objects.contains(id.as_str()));
    let meetings = &app.sidebar.meetings;
    app.sidebar.unread.retain(|id| {
        id == model::AGENT_ROOT_ID
            || live_objects.contains(id.as_str())
            || meetings.contains_key(id)
    });
    if app
        .sidebar
        .outgoing_target
        .as_deref()
        .is_some_and(|id| id != model::AGENT_ROOT_ID && !live_objects.contains(id))
    {
        app.sidebar.outgoing_target = None;
    }
    if app
        .sidebar
        .result_report
        .as_ref()
        .is_some_and(|report| !live_objects.contains(report.process_id.as_str()))
    {
        app.sidebar.result_report = None;
    }
    if app.sidebar.branch_draft.as_ref().is_some_and(|draft| {
        !model::is_root_id(&draft.target_id) && !live_objects.contains(draft.target_id.as_str())
    }) {
        app.sidebar.branch_draft = None;
    }
    if app
        .sidebar
        .settings_target
        .as_deref()
        .is_some_and(|id| !model::is_root_id(id) && !live_objects.contains(id))
    {
        app.sidebar.close_settings();
    }
    if app.sidebar.selected_tree.as_deref().is_some_and(|id| {
        !model::is_root_id(id)
            && !model::is_screen_id(id)
            && !live_objects.contains(id)
            && !app.sidebar.meetings.contains_key(id)
    }) {
        app.sidebar.select_poly();
    }
    if app.sidebar.selected_tree.is_none() {
        app.sidebar.select_poly();
    }

    if let Some(object_id) = app
        .selected_objects
        .iter()
        .find(|id| live_objects.contains(id.as_str()))
        .cloned()
    {
        app.sidebar.select_target(object_id.clone());
        app.sidebar
            .expanded
            .extend(model::ancestor_ids(&published.geometry.objects, &object_id));
    }
}

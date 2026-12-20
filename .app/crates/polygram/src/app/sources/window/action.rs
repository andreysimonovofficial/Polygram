use super::super::model::MetricBinding;
use super::complete_pending_binding::complete_pending_binding;
use crate::app::sources::SourceDeleteConfirmation;
use crate::app::PolygramApp;

#[derive(Clone)]
pub(crate) enum Action {
    SelectSource(String),
    SelectMetric(String),
    ClearMetric,
    AddSource,
    EditSource(String),
    Refresh(String, bool),
    Delete(String),
    DeleteMany(Vec<String>),
    PermanentlyDelete(Vec<String>),
    Restore(String),
    RestoreMany(Vec<String>),
    ReorderSource {
        source_id: String,
        target_id: String,
        after: bool,
    },
    BeginBinding(MetricBinding),
    CancelPendingBinding,
    AddPendingBinding {
        source_id: String,
        metric_id: String,
    },
    AddBinding {
        source_id: String,
        metric_id: String,
        binding: MetricBinding,
    },
    RemoveBinding {
        source_id: String,
        metric_id: String,
        binding: MetricBinding,
    },
}

pub(super) fn apply_actions(app: &mut PolygramApp, actions: Vec<Action>) {
    for action in actions {
        match action {
            Action::SelectSource(id) => {
                app.sources.ui.view.selected_source = Some(id);
                app.sources.ui.view.selected_metric = None;
            }
            Action::SelectMetric(id) => app.sources.ui.view.selected_metric = Some(id),
            Action::ClearMetric => app.sources.ui.view.selected_metric = None,
            Action::AddSource => app.sources.add_source(),
            Action::EditSource(id) => app.sources.edit_source(&id),
            Action::Refresh(id, discover) => app.sources.refresh_source(&id, discover),
            Action::Delete(id) => {
                app.sources.ui.confirm_delete = Some(SourceDeleteConfirmation {
                    source_ids: vec![id],
                    permanent: false,
                })
            }
            Action::DeleteMany(source_ids) => {
                app.sources.ui.confirm_delete = Some(SourceDeleteConfirmation {
                    source_ids,
                    permanent: false,
                })
            }
            Action::PermanentlyDelete(source_ids) => {
                app.sources.ui.confirm_delete = Some(SourceDeleteConfirmation {
                    source_ids,
                    permanent: true,
                })
            }
            Action::Restore(id) => app.sources.registry_mut().set_deleted(&id, false),
            Action::RestoreMany(source_ids) => {
                for id in source_ids {
                    app.sources.registry_mut().set_deleted(&id, false);
                }
                app.sources.ui.selected_sources.clear();
            }
            Action::ReorderSource {
                source_id,
                target_id,
                after,
            } => app
                .sources
                .registry_mut()
                .move_source(&source_id, &target_id, after),
            Action::BeginBinding(binding) => app.sources.open_for_binding(binding),
            Action::CancelPendingBinding => {
                app.sources.ui.pending_binding = None;
                app.sources.ui.binding_search.clear();
            }
            Action::AddPendingBinding {
                source_id,
                metric_id,
            } => complete_pending_binding(app, &source_id, &metric_id),
            Action::AddBinding {
                source_id,
                metric_id,
                binding,
            } => {
                app.sources.add_binding(&source_id, &metric_id, binding);
                app.sources.refresh_source(&source_id, false);
            }
            Action::RemoveBinding {
                source_id,
                metric_id,
                binding,
            } => {
                app.sources
                    .registry_mut()
                    .remove_binding(&source_id, &metric_id, &binding);
            }
        }
    }
}

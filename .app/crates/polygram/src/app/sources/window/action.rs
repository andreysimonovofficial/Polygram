use super::super::model::MetricBinding;
use super::complete_pending_binding::complete_pending_binding;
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
    Restore(String),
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
            Action::Delete(id) => app.sources.ui.confirm_delete = Some(id),
            Action::Restore(id) => app.sources.registry_mut().set_deleted(&id, false),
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

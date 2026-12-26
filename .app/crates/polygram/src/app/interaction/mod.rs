//! Взаимодействие с пользователем: контекстное меню, диалоги показателей.

pub mod add_metric;
pub mod cover_modal;
pub mod create_process;
pub mod linked_processes;
pub mod metric_menu;
pub mod overlap_notification;
pub mod place_object;
pub mod rename;

mod context_menu;
mod placement;
mod rename_dialog;

pub use context_menu::context_menu;
pub(crate) use placement::cell_with_one_cell_gap;
pub use rename_dialog::rename_dialog;

/// Состояние вложенного подменю контекстного меню (только для пустого места холста).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContextSubmenu {
    #[default]
    None,
    Create,
    View,
    Session,
    Settings,
}

//! Взаимодействие с пользователем: контекстное меню, диалоги показателей.

pub mod cover_modal;
pub mod create_process;
pub mod linked_processes;
pub mod metric;
pub mod overlap_notification;
pub mod place_object;
pub mod rename;

mod context_menu;
mod placement;
mod rename_dialog;

pub use context_menu::context_menu;
pub(crate) use placement::cell_with_one_cell_gap;
pub use rename_dialog::rename_dialog;

/// Меню правого клика: где открыто и к чему относится.
#[derive(Default)]
pub struct MenuState {
    /// Экранная позиция последнего правого клика по холсте.
    pub(crate) position: Option<egui::Pos2>,
    /// Объект, на который был сделан правый клик.
    pub(crate) object: Option<String>,
    /// Конкретный показатель под правым кликом.
    pub(crate) metric: Option<crate::app::dialogs::MetricTarget>,
    /// Список Процессов, связанных с нажатым показателем.
    pub(crate) linked: Option<linked_processes::LinkedProcesses>,
    pub(crate) just_opened: bool,
    pub(crate) submenu: ContextSubmenu,
}

/// Состояние вложенного подменю контекстного меню (только для пустого места холста).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContextSubmenu {
    #[default]
    None,
    Create,
    View,
    Session,
}

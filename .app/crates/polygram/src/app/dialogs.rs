//! Состояние диалогов приложения Polygram.
//! Хранит буферы ввода для добавления показателя, изменения показателя,
//! подтверждений удаления и др.

use crate::app::interaction::place_object::PlaceObjectConfirmData;
use crate::app::interaction::metric::MetricDialog;
use polygram_core::Direction;

/// Переименование узла.
#[derive(Default)]
pub struct RenameState {
    pub(crate) target: Option<String>,
    pub(crate) input: String,
}

/// Какие окна были открыты в прошлом кадре: журнал пишет только перемены.
#[derive(Default)]
pub struct OpenedDialogs {
    pub(crate) cover: bool,
    pub(crate) place_object: bool,
    pub(crate) rename: bool,
    pub(crate) edit: bool,
}

/// Конкретная запись Процесса, выбранная для контекстных действий.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricTarget {
    pub object_id: String,
    pub direction: Direction,
    pub entry_id: String,
}

/// Состояние диалогов приложения.
#[derive(Clone, Default)]
pub struct DialogState {
    pub rename_target: Option<String>,
    pub rename_input: String,
    pub edit_target: Option<String>,
    pub edit_input: String,
    /// Ожидает подтверждения размещения объекта в объекте («Поместить Объект в Объект»):
    /// (id объекта, имя объекта, вид объекта, id цели, имя цели, вид цели, клетка размещения, стартовая клетка).
    pub place_object_confirm: Option<PlaceObjectConfirmData>,
    /// Окно нового или изменяемого показателя.
    pub metric: Option<MetricDialog>,
    pub delete_confirm: Option<Vec<String>>,
    /// Состояние модального окна «Настроить обложку».
    pub cover_modal_open: bool,
    pub cover_modal_object: Option<String>,
    pub cover_modal_icon: String,
    pub cover_modal_search: String,
    /// Сетка иконок уже прокручена к выбранной иконке при открытии модального окна.
    pub cover_modal_scrolled: bool,
}

impl DialogState {
    pub fn new() -> Self {
        Self {
            rename_target: None,
            rename_input: String::new(),
            edit_target: None,
            edit_input: String::new(),
            place_object_confirm: None,
            metric: None,
            delete_confirm: None,
            cover_modal_open: false,
            cover_modal_object: None,
            cover_modal_icon: String::new(),
            cover_modal_search: String::new(),
            cover_modal_scrolled: false,
        }
    }

    pub fn reset_rename(&mut self) {
        self.rename_target = None;
        self.rename_input.clear();
    }

    pub fn reset_edit(&mut self) {
        self.edit_target = None;
        self.edit_input.clear();
    }

    pub fn reset_cover_modal(&mut self) {
        self.cover_modal_open = false;
        self.cover_modal_object = None;
        self.cover_modal_icon.clear();
        self.cover_modal_search.clear();
        self.cover_modal_scrolled = false;
    }

}

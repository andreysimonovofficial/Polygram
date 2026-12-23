//! Состояние диалогов приложения Polygram.
//! Хранит буферы ввода для добавления показателя, изменения показателя,
//! подтверждений удаления и др.

use crate::app::interaction::place_object::PlaceObjectConfirmData;
use chrono::{NaiveDate, NaiveTime};
use polygram_core::{Direction, MetricKind};

/// Конкретная запись Процесса, выбранная для контекстных действий.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricTarget {
    pub object_id: String,
    pub direction: Direction,
    pub entry_id: String,
}

/// Черновик отдельного окна изменения показателя.
#[derive(Clone, Debug)]
pub struct MetricEditDialog {
    pub target: MetricTarget,
    pub name: String,
    pub description: String,
    pub value: String,
    pub original_value: polygram_core::MetricValue,
    pub unit: String,
    pub kind: polygram_core::MetricKind,
    pub date: Option<NaiveDate>,
    pub date_popup_open: bool,
    pub time: Option<NaiveTime>,
    pub error: Option<String>,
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
    pub add_metric_target: Option<(String, Direction)>,
    /// Отдельное редактирование существующей записи через контекстное меню.
    pub metric_edit: Option<MetricEditDialog>,
    pub add_metric_process_name: String,
    pub add_metric_name: String,
    pub add_metric_description: String,
    pub add_metric_kind: MetricKind,
    pub add_metric_value: String,
    pub add_metric_date: Option<NaiveDate>,
    pub add_metric_date_popup_open: bool,
    pub add_metric_time: Option<NaiveTime>,
    pub add_metric_unit: String,
    pub add_metric_api_connector: String,
    pub add_metric_api_cell: String,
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
            add_metric_target: None,
            metric_edit: None,
            add_metric_process_name: String::new(),
            add_metric_name: String::new(),
            add_metric_description: String::new(),
            add_metric_kind: MetricKind::Number,
            add_metric_value: String::new(),
            add_metric_date: None,
            add_metric_date_popup_open: false,
            add_metric_time: None,
            add_metric_unit: String::new(),
            add_metric_api_connector: String::new(),
            add_metric_api_cell: String::new(),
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

    pub fn reset_add_metric(&mut self) {
        self.add_metric_target = None;
        self.add_metric_process_name.clear();
        self.add_metric_name.clear();
        self.add_metric_description.clear();
        self.add_metric_value.clear();
        self.add_metric_date = None;
        self.add_metric_date_popup_open = false;
        self.add_metric_time = None;
        self.add_metric_unit.clear();
        self.add_metric_api_connector.clear();
        self.add_metric_api_cell.clear();
        self.add_metric_kind = MetricKind::Number;
    }

    pub fn reset_cover_modal(&mut self) {
        self.cover_modal_open = false;
        self.cover_modal_object = None;
        self.cover_modal_icon.clear();
        self.cover_modal_search.clear();
        self.cover_modal_scrolled = false;
    }

    pub fn can_add_metric(
        &self,
        object_id: &str,
        dir: Direction,
        geometry: &polygram_core::Geometry,
    ) -> bool {
        let n = match dir {
            Direction::Request => geometry
                .objects
                .iter()
                .find(|o| o.id == *object_id)
                .map(|o| o.requests.len())
                .unwrap_or(0),
            Direction::Result => geometry
                .objects
                .iter()
                .find(|o| o.id == *object_id)
                .map(|o| o.results.len())
                .unwrap_or(0),
        };
        n < polygram_core::types::MAX_UI_METRICS_PER_SIDE
    }

    pub fn add_metric_defaults(&mut self, object_id: String, dir: Direction, n: usize) {
        self.add_metric_target = Some((object_id, dir));
        self.add_metric_name = match dir {
            Direction::Request => format!("request{}", n + 1),
            Direction::Result => format!("result{}", n + 1),
        };
        self.add_metric_description.clear();
        self.add_metric_kind = MetricKind::Number;
        self.add_metric_value = "0".to_owned();
        self.add_metric_date = None;
        self.add_metric_date_popup_open = false;
        self.add_metric_time = None;
        self.add_metric_unit = String::new();
    }
}

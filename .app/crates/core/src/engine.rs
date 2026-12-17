//! Движок — единственный владелец графа.

mod apply;
mod journal;
mod projection;
mod virtual_input;

pub use self::virtual_input::VirtualInputState;

use crate::{
    command::Command,
    error::{EngineError, Result},
    event::EventKind,
    hierarchy::Hierarchy,
    layout::Layout,
    types::{Direction, EntryIx, MetricDefIx, MetricKind, MetricValue, ObjectIx, StatusCode},
    values::Values,
};

pub(crate) fn same_val(a: &MetricValue, b: &MetricValue) -> bool {
    a == b
}

pub(crate) fn same_val_opt(a: &Option<MetricValue>, b: &Option<MetricValue>) -> bool {
    a == b
}

#[derive(Clone, Debug)]
pub struct Engine {
    pub(crate) name: String,
    pub(crate) hier: Hierarchy,
    pub(crate) vals: Values,
    pub(crate) layout: Layout,
    pub(crate) log: crate::event::EventLog,
    pub(crate) rev: u64,
    pub(crate) geo_rev: u64,
    pub(crate) pending: Vec<EventKind>,
    pub(crate) scratch_changes: Vec<(EntryIx, StatusCode, StatusCode)>,
    pub(crate) camera_fit_requested: bool,
    pub(crate) auto_screenshot: bool,
    pub(crate) virtual_input: VirtualInputState,
    pub(crate) command_journal: Vec<Command>,
}

const EVENT_LOG_CAPACITY: usize = 200_000;

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        let mut engine = Self::with_capacity(0, 0);
        let _ = engine.hier.add_metric_def(
            Some("по умолчанию".to_owned()),
            "по умолчанию".to_owned(),
            MetricKind::Number,
            "ед.".to_owned(),
            None,
        );
        engine
    }

    pub fn with_capacity(objects: usize, edges: usize) -> Self {
        Self {
            name: "Новый граф".to_owned(),
            hier: Hierarchy::with_capacity(objects, edges),
            vals: Values::new(),
            layout: Layout::new(),
            log: crate::event::EventLog::new(EVENT_LOG_CAPACITY),
            rev: 0,
            geo_rev: 0,
            pending: Vec::new(),
            scratch_changes: Vec::new(),
            camera_fit_requested: false,
            auto_screenshot: false,
            virtual_input: VirtualInputState::default(),
            command_journal: Vec::new(),
        }
    }

    /// Возвращает успешно применённые долговечные команды в порядке их выполнения.
    ///
    /// В журнал не попадают временные команды управления окном, сервером и виртуальным вводом.
    pub fn command_journal(&self) -> &[Command] {
        &self.command_journal
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }
    pub fn geometry_rev(&self) -> u64 {
        self.geo_rev
    }
    /// Поиск ближайшей свободной клетки spiral-ом от (cx, cy) в клетках сетки.
    /// `ignore` — объект, которого нужно игнорировать при проверке пересечения.
    pub fn find_free_near(
        &self,
        w: i32,
        h: i32,
        cx: i32,
        cy: i32,
        ignore: Option<ObjectIx>,
        max_radius: i32,
    ) -> Option<(i32, i32)> {
        self.layout.find_free_near(w, h, cx, cy, ignore, max_radius)
    }
    pub fn hierarchy(&self) -> &Hierarchy {
        &self.hier
    }
    pub fn values(&self) -> &Values {
        &self.vals
    }

    pub fn find_object(&self, ext: &str) -> Result<ObjectIx> {
        self.hier
            .find_object(ext)
            .ok_or_else(|| EngineError::ObjectNotFound(ext.to_owned()))
    }
    pub fn find_metric_def(&self, ext: &str) -> Result<MetricDefIx> {
        self.hier
            .find_metric_def(ext)
            .ok_or_else(|| EngineError::MetricDefNotFound(ext.to_owned()))
    }
    pub fn find_entry(&self, object: &str, entry: &str) -> Result<(ObjectIx, EntryIx)> {
        let oix = self.find_object(object)?;
        let eix = self
            .hier
            .find_entry(oix, entry)
            .ok_or_else(|| EngineError::EntryNotFound(entry.to_owned()))?;
        Ok((oix, eix))
    }

    /// Найти запись строго по внешнему объекту, стабильному ID и направлению.
    pub fn find_entry_in_direction(
        &self,
        object: &str,
        entry: &str,
        direction: Direction,
    ) -> Result<(ObjectIx, EntryIx)> {
        let object_ix = self.find_object(object)?;
        let mut matches = self.hier.live_object_metrics().filter(|&entry_ix| {
            let metadata = self.hier.object_metric(entry_ix);
            if metadata.ext_id != entry || metadata.direction != direction {
                return false;
            }
            metadata.object == object_ix
                || self.hier.object(metadata.object).parent == Some(object_ix)
        });
        if let Some(entry_ix) = matches.next() {
            if matches.next().is_some() {
                return Err(EngineError::InvalidConnection(format!(
                    "несколько записей «{entry}» найдены в направлении {direction:?}"
                )));
            }
            return Ok((object_ix, entry_ix));
        }
        // Старые журналы могли адресовать запись через прежний ID контейнера.
        let (_, entry_ix) = self.find_entry(object, entry)?;
        if self.hier.object_metric(entry_ix).direction == direction {
            Ok((object_ix, entry_ix))
        } else {
            Err(EngineError::EntryNotFound(entry.to_owned()))
        }
    }

    pub fn sync_sizes(&mut self) {
        // Индексы назначаются по слотам, а не по текущему числу живых сущностей.
        // После удалений live_count меньше следующего индекса, поэтому таблицы
        // должны сохранять ёмкость по всем выделенным слотам.
        let n_objects = self.hier.object_slots();
        let n_metrics = self.hier.object_metric_slots();
        let n_edges = self.hier.edge_slots();
        self.vals.ensure(n_metrics, n_edges);
        self.layout.ensure(n_objects);
    }

    pub fn plan_refit(&self, _oix: ObjectIx, _n_req: usize, _n_out: usize) -> Result<Option<()>> {
        Ok(None)
    }

    pub fn apply_refit(&mut self, _oix: ObjectIx, _plan: Option<()>) {}

    pub fn camera_fit_requested(&self) -> bool {
        self.camera_fit_requested
    }
    pub fn auto_screenshot(&self) -> bool {
        self.auto_screenshot
    }
    pub fn virtual_input(&self) -> &VirtualInputState {
        &self.virtual_input
    }
}

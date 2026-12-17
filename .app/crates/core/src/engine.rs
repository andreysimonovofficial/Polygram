//! Движок — единственный владелец графа.

use crate::{
    command::*,
    commit::finish,
    error::{EngineError, Result},
    event::EventKind,
    geometry::{EntryGeom, Geometry, ObjectGeom},
    hierarchy::Hierarchy,
    layout::Layout,
    types::*,
    values::{DynamicState, Values},
    views::MetricDefView,
};

pub(crate) fn same_val(a: &MetricValue, b: &MetricValue) -> bool {
    a == b
}

pub(crate) fn same_val_opt(a: &Option<MetricValue>, b: &Option<MetricValue>) -> bool {
    a == b
}

fn references_skipped_entry(
    command: &Command,
    skipped: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    let contains =
        |object: &String, entry: &String| skipped.contains(&(object.clone(), entry.clone()));
    match command {
        Command::SetValue { object, entry, .. }
        | Command::SetFact { object, entry, .. }
        | Command::SetRequired { object, entry, .. }
        | Command::SetMax { object, entry, .. }
        | Command::RemoveMetricEntry { object, entry }
        | Command::RenameMetricEntry { object, entry, .. }
        | Command::SetEntryDescription { object, entry, .. }
        | Command::SetInProcess { object, entry, .. } => contains(object, entry),
        Command::AddMetricEntry {
            object,
            id: Some(entry),
            ..
        } => contains(object, entry),
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        }
        | Command::Disconnect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } => contains(from_object, from_entry) || contains(to_object, to_entry),
        _ => false,
    }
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

    /// Восстанавливает движок последовательным повторным применением команд из журнала.
    ///
    /// Каждая команда заново выполняется и пересчитывает состояние; журнал результата содержит
    /// только долговечные команды без дополнительных копий.
    ///
    /// # Errors
    ///
    /// Возвращает индекс команды, которую не удалось применить, и соответствующую ошибку.
    pub fn from_command_journal(
        commands: Vec<Command>,
    ) -> std::result::Result<Self, (usize, EngineError)> {
        let mut engine = Self::new();
        for (index, command) in commands.into_iter().enumerate() {
            if let Err(error) = engine.apply(Scope::Root, command) {
                return Err((index, error));
            }
        }
        Ok(engine)
    }

    /// Восстанавливает старые журналы без потери всей карты после смены инвариантов.
    /// Новые команды всегда проходят строгий `apply`; миграция существует только здесь.
    pub fn from_command_journal_migrating(
        commands: Vec<Command>,
    ) -> std::result::Result<(Self, Vec<String>), (usize, EngineError)> {
        let mut engine = Self::new();
        let mut warnings = Vec::new();
        let mut skipped_entries = std::collections::BTreeSet::new();
        for (index, command) in commands.into_iter().enumerate() {
            if references_skipped_entry(&command, &skipped_entries) {
                warnings.push(format!(
                    "Команда {} пропущена вслед за устаревшим Показателем",
                    index + 1
                ));
                continue;
            }
            match engine.apply(Scope::Root, command.clone()) {
                Ok(_) => continue,
                Err(error) => {
                    let migrated_value = match &command {
                        Command::SetValue {
                            object,
                            entry,
                            value,
                        }
                        | Command::SetFact {
                            object,
                            entry,
                            fact: value,
                        } => {
                            let request_exists = engine
                                .find_entry_in_direction(object, entry, Direction::Request)
                                .is_ok();
                            let result_exists = engine
                                .find_entry_in_direction(object, entry, Direction::Result)
                                .is_ok();
                            if request_exists && !result_exists {
                                Some((object.clone(), entry.clone(), value.clone()))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some((object, entry, value)) = migrated_value {
                        engine
                            .apply(
                                Scope::Root,
                                Command::SetRequired {
                                    object,
                                    entry,
                                    required: value,
                                },
                            )
                            .map_err(|migration_error| (index, migration_error))?;
                        warnings.push(format!(
                            "Команда {}: прежнее внешнее значение Запроса перенесено в его План",
                            index + 1
                        ));
                        continue;
                    }
                    match &command {
                        Command::Connect { .. } => {
                            warnings.push(format!(
                                "Команда {}: недопустимая, повторная или устаревшая связь не восстановлена ({error})",
                                index + 1
                            ));
                        }
                        Command::Disconnect { .. } => {
                            warnings.push(format!(
                                "Команда {}: связь уже отсутствовала ({error})",
                                index + 1
                            ));
                        }
                        Command::SetValue { .. }
                        | Command::SetFact { .. }
                        | Command::SetRequired { .. }
                        | Command::SetMax { .. }
                        | Command::SetInProcess { .. }
                        | Command::RemoveMetricEntry { .. }
                        | Command::RenameMetricEntry { .. }
                        | Command::SetEntryDescription { .. }
                            if matches!(
                                error,
                                EngineError::EntryNotFound(_) | EngineError::ObjectNotFound(_)
                            ) =>
                        {
                            warnings.push(format!(
                                "Команда {}: устаревшее изменение отсутствующей записи пропущено",
                                index + 1
                            ));
                        }
                        Command::AddMetricEntry { object, id, .. }
                            if matches!(error, EngineError::InvalidConnection(_)) =>
                        {
                            if let Some(entry) = id {
                                skipped_entries.insert((object.clone(), entry.clone()));
                            }
                            warnings.push(format!(
                                "Команда {}: Показатель вне Процесса не восстановлен ({error})",
                                index + 1
                            ));
                        }
                        Command::SetInProcess { object, entry, .. }
                            if engine
                                .find_entry_in_direction(object, entry, Direction::Request)
                                .is_ok() =>
                        {
                            warnings.push(format!(
                                "Команда {}: состояние выполнения относится только к Результату",
                                index + 1
                            ));
                        }
                        Command::SetRequired { object, entry, .. }
                            if engine
                                .find_entry_in_direction(object, entry, Direction::Result)
                                .is_ok() =>
                        {
                            warnings.push(format!(
                                "Команда {}: прежний ручной План Результата заменён вычислением",
                                index + 1
                            ));
                        }
                        _ => return Err((index, error)),
                    }
                }
            }
        }
        Ok((engine, warnings))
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

    pub fn apply(&mut self, _scope: Scope, cmd: Command) -> Result<crate::command::Applied> {
        let journal_command = cmd.is_durable().then(|| cmd.clone());
        let result = crate::commands::exec(self, cmd);
        finish(self);
        result.map(|mut a| {
            if let Some(command) = journal_command {
                self.command_journal.push(command);
            }
            a.rev = self.rev;
            a
        })
    }

    pub fn apply_batch(
        &mut self,
        _scope: Scope,
        cmds: Vec<Command>,
    ) -> std::result::Result<Vec<crate::command::Applied>, (usize, EngineError)> {
        let mut out = Vec::with_capacity(cmds.len());
        for (i, cmd) in cmds.into_iter().enumerate() {
            let journal_command = cmd.is_durable().then(|| cmd.clone());
            match crate::commands::exec(self, cmd) {
                Ok(a) => {
                    if let Some(command) = journal_command {
                        self.command_journal.push(command);
                    }
                    out.push(a);
                }
                Err(e) => {
                    finish(self);
                    return Err((i, e));
                }
            }
        }
        finish(self);
        for a in &mut out {
            a.rev = self.rev;
        }
        Ok(out)
    }

    pub fn geometry(&self) -> Geometry {
        self.hier_to_geometry()
    }

    pub fn dynamic_state(&self) -> DynamicState {
        self.vals.snapshot(self.rev)
    }

    pub fn metric_def_views(&self) -> Vec<MetricDefView> {
        self.hier
            .live_metric_defs()
            .map(|ix| {
                let md = self.hier.metric_def(ix);
                MetricDefView {
                    id: md.ext_id.clone(),
                    name: md.name.clone(),
                    kind: md.kind,
                    unit: md.unit.clone(),
                    api: md.api.clone(),
                }
            })
            .collect()
    }

    fn hier_to_geometry(&self) -> Geometry {
        // z-порядок отрисовки: объекты с большим z_order попадают в конец вектора
        // и рисуются поверх остальных. Внутренние индексы ObjectIx и параллельные
        // массивы иерархии не меняются — сортировка касается только выходного
        // Vec<ObjectGeom>.
        let mut live: Vec<ObjectIx> = self.hier.live_objects().collect();
        live.sort_by_key(|&oix| self.hier.object(oix).z_order);
        let objects: Vec<ObjectGeom> = live
            .into_iter()
            .map(|oix| {
                let o = self.hier.object(oix);
                // Собираем метрики из дочерних объектов (Container → Metric).
                let mut requests: Vec<EntryGeom> = Vec::new();
                let mut results: Vec<EntryGeom> = Vec::new();
                // Для Процесса: собираем метрики из всех вложенных Контейнеров.
                // Для Контейнера: собираем метрики из прямых дочерних объектов-метрик.
                // Для Отдела и Показателя: нет метрик.
                let metric_children: Vec<ObjectIx> = match o.kind {
                    NodeKind::Process => o
                        .children
                        .iter()
                        .filter(|&&c| self.hier.objects[c.idx()].kind == NodeKind::Container)
                        .copied()
                        .collect(),
                    NodeKind::Container => o
                        .children
                        .iter()
                        .filter(|&&c| self.hier.objects[c.idx()].kind == NodeKind::Metric)
                        .copied()
                        .collect(),
                    _ => Vec::new(),
                };
                for &cix in &metric_children {
                    let c = self.hier.object(cix);
                    if c.kind == NodeKind::Container {
                        // Рекурсивно собираем метрики из контейнера.
                        for &mc in &c.children {
                            if self.hier.objects[mc.idx()].kind == NodeKind::Metric {
                                if let Some(e) = self.hier.objects[mc.idx()].entry_ix {
                                    if self.hier.object_metric(e).alive {
                                        let meta = self.hier.object_metric(e);
                                        let md = self.hier.metric_def(meta.metric_def);
                                        let geom = EntryGeom {
                                            ix: e.0,
                                            name: meta.ext_id.clone(),
                                            title: self.hier.objects[mc.idx()].name.clone(),
                                            value: self.vals.value[e.idx()].clone(),
                                            supplied: self.vals.supplied[e.idx()].clone(),
                                            unit: md.unit.clone(),
                                            description: meta.description.clone(),
                                        };
                                        match meta.direction {
                                            Direction::Request => requests.push(geom),
                                            Direction::Result => results.push(geom),
                                        }
                                    }
                                }
                            }
                        }
                    } else if c.kind == NodeKind::Metric {
                        // Прямая метрика (обратная совместимость).
                        if let Some(e) = c.entry_ix {
                            if self.hier.object_metric(e).alive {
                                let meta = self.hier.object_metric(e);
                                let md = self.hier.metric_def(meta.metric_def);
                                let geom = EntryGeom {
                                    ix: e.0,
                                    name: meta.ext_id.clone(),
                                    title: self.hier.objects[c.ix.idx()].name.clone(),
                                    value: self.vals.value[e.idx()].clone(),
                                    supplied: self.vals.supplied[e.idx()].clone(),
                                    unit: md.unit.clone(),
                                    description: meta.description.clone(),
                                };
                                match meta.direction {
                                    Direction::Request => requests.push(geom),
                                    Direction::Result => results.push(geom),
                                }
                            }
                        }
                    }
                }
                // Также включаем прямые записи (обратная совместимость с Process/Department).
                for &e in &o.requests {
                    if self.hier.object_metric(e).alive {
                        let meta = self.hier.object_metric(e);
                        let md = self.hier.metric_def(meta.metric_def);
                        requests.push(EntryGeom {
                            ix: e.0,
                            name: meta.ext_id.clone(),
                            title: md.name.clone(),
                            value: self.vals.value[e.idx()].clone(),
                            supplied: self.vals.supplied[e.idx()].clone(),
                            unit: md.unit.clone(),
                            description: meta.description.clone(),
                        });
                    }
                }
                for &e in &o.results {
                    if self.hier.object_metric(e).alive {
                        let meta = self.hier.object_metric(e);
                        let md = self.hier.metric_def(meta.metric_def);
                        results.push(EntryGeom {
                            ix: e.0,
                            name: meta.ext_id.clone(),
                            title: md.name.clone(),
                            value: self.vals.value[e.idx()].clone(),
                            supplied: self.vals.supplied[e.idx()].clone(),
                            unit: md.unit.clone(),
                            description: meta.description.clone(),
                        });
                    }
                }
                let rect = self.layout.rect_of(oix);
                ObjectGeom {
                    ix: oix.0,
                    id: o.id.clone(),
                    name: o.name.clone(),
                    kind: o.kind,
                    rect,
                    direction: o.direction,
                    requests,
                    results,
                    parent: o.parent.map(|p| self.hier.object(p).id.clone()),
                    icon: o.icon.clone(),
                    description: o.description.clone(),
                }
            })
            .collect();
        let edges: Vec<crate::geometry::EdgeGeom> = self
            .hier
            .live_edges()
            .map(|eix| {
                let e = self.hier.edge(eix);
                crate::geometry::EdgeGeom {
                    ix: eix.0,
                    from: e.from.0,
                    to: e.to.0,
                }
            })
            .collect();
        Geometry {
            rev: self.geo_rev,
            objects,
            edges,
        }
    }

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

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct VirtualInputState {
    pub target_x: f32,
    pub target_y: f32,
    pub curve_control_x: f32,
    pub curve_control_y: f32,
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub mouse_left_pressed: bool,
    pub mouse_right_pressed: bool,
    pub mouse_middle_pressed: bool,
    pub keyboard_text: String,
    pub keyboard_keys: Vec<String>,
    pub wheel_delta: (f32, f32),
    pub draw_shape: Option<(u8, f32, f32)>,
    pub drag_target: Option<String>,
    pub drag_to: Option<(f32, f32)>,
    pub path_points: Vec<(f32, f32)>,
    pub path_index: usize,
}

impl VirtualInputState {
    pub fn default() -> Self {
        Self {
            target_x: 0.0,
            target_y: 0.0,
            curve_control_x: 0.0,
            curve_control_y: 0.0,
            mouse_x: 0.0,
            mouse_y: 0.0,
            mouse_left_pressed: false,
            mouse_right_pressed: false,
            mouse_middle_pressed: false,
            keyboard_text: String::new(),
            keyboard_keys: Vec::new(),
            wheel_delta: (0.0, 0.0),
            draw_shape: None,
            drag_target: None,
            drag_to: None,
            path_points: Vec::new(),
            path_index: 0,
        }
    }
}

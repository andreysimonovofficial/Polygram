//! Команды показателей-def (глобальные показатели).

use crate::engine::Engine;
use crate::{command::Applied, error::Result, types::*};

pub fn handle_add_metric_def(
    engine: &mut Engine,
    id: Option<String>,
    name: String,
    kind: MetricKind,
    unit: String,
    api: Option<crate::types::MetricApi>,
) -> Result<Applied> {
    let ix = engine.hier.add_metric_def(id, name, kind, unit, api)?;
    engine
        .pending
        .push(crate::event::EventKind::MetricDefAdded { metric_def: ix.0 });
    engine.sync_sizes();
    Ok(Applied {
        created: Some(engine.hier.metric_def(ix).ext_id.clone()),
        ..Applied::default()
    })
}

pub fn handle_remove_metric_def(engine: &mut Engine, metric_def: &str) -> Result<Applied> {
    let ix = engine.find_metric_def(metric_def)?;
    engine.hier.remove_metric_def(ix);
    engine
        .pending
        .push(crate::event::EventKind::MetricDefRemoved { metric_def: ix.0 });
    Ok(Applied::default())
}

pub fn handle_rename_metric_def(
    engine: &mut Engine,
    metric_def: &str,
    name: String,
) -> Result<Applied> {
    let ix = engine.find_metric_def(metric_def)?;
    engine.hier.rename_metric_def(ix, name);
    engine
        .pending
        .push(crate::event::EventKind::MetricDefRenamed { metric_def: ix.0 });
    Ok(Applied::default())
}

/// Меняет тип показателя. Тип общий для всей связи, поэтому меняются и показатели, с которыми он связан.
pub fn handle_set_metric_def_kind(
    engine: &mut Engine,
    metric_def: &str,
    kind: MetricKind,
) -> Result<Applied> {
    let mut defs = vec![engine.find_metric_def(metric_def)?];
    let mut next = 0;
    while next < defs.len() {
        let definition = defs[next];
        next += 1;
        let hier = &engine.hier;
        let own = hier
            .live_object_metrics()
            .filter(|entry| hier.object_metric(*entry).metric_def == definition);
        let linked: Vec<MetricDefIx> = own
            .flat_map(|entry| {
                let to = hier.out_entries(entry).map(|edge| hier.edge(edge).to);
                to.chain(hier.in_entries(entry).map(|edge| hier.edge(edge).from))
                    .collect::<Vec<_>>()
            })
            .map(|entry| hier.object_metric(entry).metric_def)
            .collect();
        for definition in linked {
            if !defs.contains(&definition) {
                defs.push(definition);
            }
        }
    }
    let repeats = kind == MetricKind::Repeat;
    if repeats
        && engine
            .hier
            .live_object_metrics()
            .map(|entry| engine.hier.object_metric(entry))
            .any(|meta| meta.direction == Direction::Result && defs.contains(&meta.metric_def))
    {
        return Err(crate::error::EngineError::InvalidConnection(
            "повтор бывает только в Запросе, а этот показатель есть и в Результате".to_owned(),
        ));
    }
    for definition in &defs {
        engine.hier.set_metric_def_kind(*definition, kind);
        engine
            .pending
            .push(crate::event::EventKind::MetricDefRenamed {
                metric_def: definition.0,
            });
    }
    let entries: Vec<EntryIx> = engine
        .hier
        .live_object_metrics()
        .filter(|entry| defs.contains(&engine.hier.object_metric(*entry).metric_def))
        .collect();
    for entry in entries {
        engine.vals.convert(entry, kind);
        if !crate::formula::number_kind(kind) {
            engine.hier.object_metrics[entry.idx()].formula.clear();
        }
        engine
            .pending
            .push(crate::event::EventKind::MetricChanged { metric: entry.0 });
    }
    Ok(Applied::default())
}

pub fn handle_set_metric_def_unit(
    engine: &mut Engine,
    metric_def: &str,
    unit: String,
) -> Result<Applied> {
    let ix = engine.find_metric_def(metric_def)?;
    engine.hier.set_metric_def_unit(ix, unit);
    engine
        .pending
        .push(crate::event::EventKind::MetricDefRenamed { metric_def: ix.0 });
    Ok(Applied::default())
}

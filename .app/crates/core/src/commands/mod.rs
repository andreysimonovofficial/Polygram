use crate::engine::Engine;
use crate::{command::Applied, command::Command, error::Result};

mod auto_layout;
mod layout;
mod metric_defs;
mod metric_entries;
mod runtime;
mod virtual_input;

pub use crate::objects::{
    handle_add_object, handle_remove_object, handle_rename_object, handle_set_object_description,
    handle_set_object_icon, handle_set_object_parent,
};
pub use auto_layout::handle_auto_layout;
pub use layout::handle_move_object;
pub use metric_defs::{
    handle_add_metric_def, handle_remove_metric_def, handle_rename_metric_def,
    handle_set_metric_def_kind, handle_set_metric_def_unit,
};
pub use metric_entries::{
    handle_add_metric_entry, handle_remove_metric_entry, handle_rename_metric_entry,
    handle_reorder_metric_entry, handle_set_entry_description, handle_set_fact, handle_set_formula,
    handle_set_in_process, handle_set_max, handle_set_required, handle_set_value,
};

fn advance(engine: &mut Engine) -> Applied {
    engine.rev += 1;
    Applied {
        rev: engine.rev,
        created: None,
        at: None,
    }
}

fn applied_without_revision() -> Applied {
    Applied {
        rev: 0,
        created: None,
        at: None,
    }
}

pub fn exec(engine: &mut Engine, cmd: Command) -> Result<Applied> {
    if let Some(result) = runtime::try_exec(engine, &cmd) {
        return result;
    }
    if let Some(result) = virtual_input::try_exec(engine, &cmd) {
        return result;
    }
    match cmd {
        Command::AddObject {
            id,
            name,
            kind,
            at,
            parent,
            icon,
            description,
            author: _,
            direction,
        } => handle_add_object(
            engine,
            id,
            name,
            kind,
            at,
            parent,
            icon,
            description,
            direction,
        ),
        Command::RemoveObject { object } => handle_remove_object(engine, &object),
        Command::RenameObject { object, name } => handle_rename_object(engine, &object, name),
        Command::SetObjectParent { object, parent } => {
            handle_set_object_parent(engine, &object, parent)
        }
        Command::SetObjectIcon { object, icon } => handle_set_object_icon(engine, &object, icon),
        Command::SetObjectDescription {
            object,
            description,
        } => handle_set_object_description(engine, &object, description),
        Command::MoveObject { object, at } => handle_move_object(engine, &object, at),
        Command::AddMetricDef {
            id,
            name,
            kind,
            unit,
            api,
        } => handle_add_metric_def(engine, id, name, kind, unit, api),
        Command::RemoveMetricDef { metric_def } => handle_remove_metric_def(engine, &metric_def),
        Command::RenameMetricDef { metric_def, name } => {
            handle_rename_metric_def(engine, &metric_def, name)
        }
        Command::SetMetricDefKind { metric_def, kind } => {
            handle_set_metric_def_kind(engine, &metric_def, kind)
        }
        Command::SetMetricDefUnit { metric_def, unit } => {
            handle_set_metric_def_unit(engine, &metric_def, unit)
        }
        Command::AddMetricEntry {
            object,
            dir,
            id,
            metric_def,
            name,
            value,
            required,
            max,
            fact,
        } => handle_add_metric_entry(
            engine,
            &object,
            dir,
            id,
            &metric_def,
            &name,
            value,
            required,
            max,
            fact,
        ),
        Command::RemoveMetricEntry { object, entry } => {
            handle_remove_metric_entry(engine, &object, &entry)
        }
        Command::RenameMetricEntry {
            object,
            entry,
            name,
        } => handle_rename_metric_entry(engine, &object, &entry, name),
        Command::ReorderMetricEntry {
            object,
            dir,
            from_ix,
            to_ix,
        } => handle_reorder_metric_entry(engine, &object, dir, from_ix, to_ix),
        Command::SetValue {
            object,
            entry,
            value,
        } => handle_set_value(engine, &object, &entry, value),
        Command::SetRequired {
            object,
            entry,
            required,
        } => handle_set_required(engine, &object, &entry, required),
        Command::SetSupplied {
            object,
            entry,
            value,
        } => metric_entries::handle_set_supplied(engine, &object, &entry, value),
        Command::SetMax { object, entry, max } => handle_set_max(engine, &object, &entry, max),
        Command::SetFact {
            object,
            entry,
            fact,
        } => handle_set_fact(engine, &object, &entry, fact),
        Command::SetInProcess {
            object,
            entry,
            in_process,
        } => handle_set_in_process(engine, &object, &entry, in_process),
        Command::SetEntryDescription {
            object,
            entry,
            direction,
            description,
        } => handle_set_entry_description(engine, &object, &entry, direction, description),
        Command::SetFormula {
            object,
            entry,
            formula,
            direction,
        } => handle_set_formula(engine, &object, &entry, formula, direction),
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            throughput,
        } => crate::edges::handle_connect(
            engine,
            &from_object,
            &from_entry,
            &to_object,
            &to_entry,
            throughput,
        ),
        Command::Disconnect {
            from_object,
            from_entry,
            to_object,
            to_entry,
        } => crate::edges::handle_disconnect(
            engine,
            &from_object,
            &from_entry,
            &to_object,
            &to_entry,
        ),
        Command::AutoLayout => handle_auto_layout(engine),
        Command::FitCamera
        | Command::AutoScreenshot { .. }
        | Command::RestartServer
        | Command::ChangePort { .. }
        | Command::Shutdown
        | Command::ReloadConfig
        | Command::VirtualMouseMove { .. }
        | Command::VirtualMouseDown { .. }
        | Command::VirtualMouseUp { .. }
        | Command::VirtualMouseDownMiddle
        | Command::VirtualMouseUpMiddle
        | Command::VirtualKeyDown { .. }
        | Command::VirtualKeyUp { .. }
        | Command::VirtualWheel { .. }
        | Command::VirtualDrag { .. }
        | Command::VirtualKeyboardType { .. }
        | Command::VirtualDrawShape { .. }
        | Command::VirtualMouseCurve { .. }
        | Command::VirtualMousePath { .. } => {
            unreachable!("команда среды выполнения должна быть обработана отдельным модулем")
        }
    }
}

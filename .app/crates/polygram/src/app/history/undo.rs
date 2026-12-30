//! Как назвать команду карты словами и чем её вернуть.

use std::collections::BTreeSet;

use polygram_core::{Command, Direction, Engine, MetricValue, NodeKind};

use super::origin_key;
use crate::app::sidebar::result_report::with_unit;
use crate::app::PolygramApp;

/// Последнее прежнее значение, которое записала одна из прошлых команд.
fn before<T>(past: &[Command], find: impl FnMut(&Command) -> Option<T>) -> Option<T> {
    past.iter().rev().find_map(find)
}

fn is(id: &Option<String>, known: &str) -> bool {
    id.as_deref() == Some(known)
}

fn past_value(past: &[Command], object: &str, entry: &str) -> MetricValue {
    before(past, |command| match command {
        Command::SetValue {
            object: o,
            entry: e,
            value,
        } if o == object && e == entry => Some(value.clone()),
        Command::SetFact {
            object: o,
            entry: e,
            fact,
        } if o == object && e == entry => Some(fact.clone()),
        Command::AddMetricEntry {
            object: o,
            id,
            value,
            ..
        } if o == object && is(id, entry) => Some(value.clone()),
        _ => None,
    })
    .unwrap_or(MetricValue::Null)
}

fn past_supply(past: &[Command], object: &str, entry: &str) -> MetricValue {
    before(past, |command| match command {
        Command::SetSupplied {
            object: o,
            entry: e,
            value,
        } if o == object && e == entry => Some(value.clone()),
        Command::AddMetricEntry { object: o, id, .. } if o == object && is(id, entry) => {
            Some(MetricValue::Null)
        }
        _ => None,
    })
    .unwrap_or(MetricValue::Null)
}

fn past_plan(past: &[Command], object: &str, entry: &str) -> MetricValue {
    before(past, |command| match command {
        Command::SetRequired {
            object: o,
            entry: e,
            required,
        } if o == object && e == entry => Some(required.clone()),
        Command::AddMetricEntry {
            object: o,
            id,
            required,
            ..
        } if o == object && is(id, entry) => Some(required.clone()),
        _ => None,
    })
    .unwrap_or(MetricValue::Null)
}

fn past_name(past: &[Command], object: &str) -> Option<String> {
    before(past, |command| match command {
        Command::RenameObject { object: o, name } if o == object => Some(name.clone()),
        Command::AddObject { id, name, .. } if is(id, object) => Some(name.clone()),
        _ => None,
    })
}

fn past_entry_name(past: &[Command], object: &str, entry: &str) -> Option<String> {
    before(past, |command| match command {
        Command::RenameMetricEntry {
            object: o,
            entry: e,
            name,
        } if o == object && e == entry => Some(name.clone()),
        Command::AddMetricEntry {
            object: o,
            id,
            name,
            ..
        } if o == object && is(id, entry) => Some(name.clone()),
        _ => None,
    })
}

/// Команды, после которых карта снова такая, как до команды `index`. Пусто — вернуть нечем.
pub(super) fn inverse(journal: &[Command], index: usize) -> Vec<Command> {
    let past = &journal[..index];
    let one = match &journal[index] {
        Command::AddObject { id: Some(id), .. } => {
            Some(Command::RemoveObject { object: id.clone() })
        }
        Command::RemoveObject { object } => return removed(past, object),
        Command::RenameObject { object, .. } => {
            past_name(past, object).map(|name| Command::RenameObject {
                object: object.clone(),
                name,
            })
        }
        Command::MoveObject { object, .. } => before(past, |command| match command {
            Command::MoveObject { object: o, at } if o == object => Some(Some(*at)),
            Command::AddObject { id, at, .. } if is(id, object) => Some(*at),
            _ => None,
        })
        .flatten()
        .map(|at| Command::MoveObject {
            object: object.clone(),
            at,
        }),
        Command::SetObjectParent { object, .. } => before(past, |command| match command {
            Command::SetObjectParent { object: o, parent } if o == object => Some(parent.clone()),
            Command::AddObject { id, parent, .. } if is(id, object) => Some(parent.clone()),
            _ => None,
        })
        .map(|parent| Command::SetObjectParent {
            object: object.clone(),
            parent,
        }),
        Command::SetObjectIcon { object, .. } => before(past, |command| match command {
            Command::SetObjectIcon { object: o, icon } if o == object => Some(icon.clone()),
            Command::AddObject { id, icon, .. } if is(id, object) => {
                Some(icon.clone().unwrap_or_default())
            }
            _ => None,
        })
        .map(|icon| Command::SetObjectIcon {
            object: object.clone(),
            icon,
        }),
        Command::SetObjectDescription { object, .. } => before(past, |command| match command {
            Command::SetObjectDescription {
                object: o,
                description,
            } if o == object => Some(description.clone()),
            Command::AddObject {
                id, description, ..
            } if is(id, object) => Some(description.clone().unwrap_or_default()),
            _ => None,
        })
        .map(|description| Command::SetObjectDescription {
            object: object.clone(),
            description,
        }),
        Command::AddMetricEntry {
            object,
            id: Some(id),
            ..
        } => Some(Command::RemoveMetricEntry {
            object: object.clone(),
            entry: id.clone(),
        }),
        Command::RemoveMetricEntry { object, entry } => return removed_entry(past, object, entry),
        Command::RenameMetricEntry { object, entry, .. } => past_entry_name(past, object, entry)
            .map(|name| Command::RenameMetricEntry {
                object: object.clone(),
                entry: entry.clone(),
                name,
            }),
        Command::SetValue { object, entry, .. } => Some(Command::SetValue {
            object: object.clone(),
            entry: entry.clone(),
            value: past_value(past, object, entry),
        }),
        Command::SetSupplied { object, entry, .. } => Some(Command::SetSupplied {
            object: object.clone(),
            entry: entry.clone(),
            value: past_supply(past, object, entry),
        }),
        Command::SetRequired { object, entry, .. } => Some(Command::SetRequired {
            object: object.clone(),
            entry: entry.clone(),
            required: past_plan(past, object, entry),
        }),
        Command::SetEntryDescription {
            object,
            entry,
            direction,
            ..
        } => Some(Command::SetEntryDescription {
            object: object.clone(),
            entry: entry.clone(),
            direction: *direction,
            description: before(past, |command| match command {
                Command::SetEntryDescription {
                    object: o,
                    entry: e,
                    description,
                    ..
                } if o == object && e == entry => Some(description.clone()),
                _ => None,
            })
            .unwrap_or_default(),
        }),
        Command::SetFormula {
            object,
            entry,
            direction,
            ..
        } => Some(Command::SetFormula {
            direction: *direction,
            object: object.clone(),
            entry: entry.clone(),
            formula: before(past, |command| match command {
                Command::SetFormula {
                    object: o,
                    entry: e,
                    formula,
                    direction: side,
                } if o == object && e == entry && side == direction => Some(formula.clone()),
                _ => None,
            })
            .unwrap_or_default(),
        }),
        Command::SetMetricDefKind { metric_def, .. } => before(past, |command| match command {
            Command::SetMetricDefKind {
                metric_def: known,
                kind,
            } if known == metric_def => Some(*kind),
            Command::AddMetricDef { id, kind, .. } if is(id, metric_def) => Some(*kind),
            _ => None,
        })
        .map(|kind| Command::SetMetricDefKind {
            metric_def: metric_def.clone(),
            kind,
        }),
        Command::SetMetricDefUnit { metric_def, .. } => before(past, |command| match command {
            Command::SetMetricDefUnit {
                metric_def: known,
                unit,
            } if known == metric_def => Some(unit.clone()),
            Command::AddMetricDef { id, unit, .. } if is(id, metric_def) => Some(unit.clone()),
            _ => None,
        })
        .map(|unit| Command::SetMetricDefUnit {
            metric_def: metric_def.clone(),
            unit,
        }),
        Command::ReorderMetricEntry {
            object,
            dir,
            from_ix,
            to_ix,
        } => Some(Command::ReorderMetricEntry {
            object: object.clone(),
            dir: *dir,
            from_ix: *to_ix,
            to_ix: *from_ix,
        }),
        Command::Connect {
            from_object,
            from_entry,
            to_object,
            to_entry,
            ..
        } => Some(Command::Disconnect {
            from_object: from_object.clone(),
            from_entry: from_entry.clone(),
            to_object: to_object.clone(),
            to_entry: to_entry.clone(),
        }),
        Command::Disconnect {
            from_object,
            from_entry,
            to_object,
            to_entry,
        } => Some(
            before(past, |command| match command {
                Command::Connect {
                    from_object: a,
                    from_entry: b,
                    to_object: c,
                    to_entry: d,
                    ..
                } if (a, b, c, d) == (from_object, from_entry, to_object, to_entry) => {
                    Some(command.clone())
                }
                _ => None,
            })
            .unwrap_or_else(|| Command::Connect {
                from_object: from_object.clone(),
                from_entry: from_entry.clone(),
                to_object: to_object.clone(),
                to_entry: to_entry.clone(),
                throughput: 100.0,
            }),
        ),
        _ => None,
    };
    one.into_iter().collect()
}

/// Узел удаляется вместе со всем, что внутри: возвращаются их прошлые команды по порядку.
fn removed(past: &[Command], object: &str) -> Vec<Command> {
    let ids = |commands: Vec<Command>| -> BTreeSet<String> {
        Engine::from_command_journal_migrating(commands)
            .map(|(engine, _)| {
                engine
                    .geometry()
                    .objects
                    .iter()
                    .map(|object| object.id.clone())
                    .collect()
            })
            .unwrap_or_default()
    };
    let with = ids(past.to_vec());
    let without = ids(past
        .iter()
        .cloned()
        .chain([Command::RemoveObject {
            object: object.to_owned(),
        }])
        .collect());
    let mut gone: BTreeSet<&String> = with.difference(&without).collect();
    let name = object.to_owned();
    gone.insert(&name);
    past.iter()
        .filter(|command| objects(command).iter().any(|id| gone.contains(id)))
        .cloned()
        .collect()
}

fn removed_entry(past: &[Command], object: &str, entry: &str) -> Vec<Command> {
    let own = |o: &String, e: &String| o == object && e == entry;
    past.iter()
        .filter(|command| match command {
            Command::AddMetricEntry { object: o, id, .. } => o == object && is(id, entry),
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
            } => own(from_object, from_entry) || own(to_object, to_entry),
            _ => entry_of(command).is_some_and(|(o, e)| own(o, e)),
        })
        .cloned()
        .collect()
}

fn entry_of(command: &Command) -> Option<(&String, &String)> {
    match command {
        Command::RemoveMetricEntry { object, entry }
        | Command::RenameMetricEntry { object, entry, .. }
        | Command::SetValue { object, entry, .. }
        | Command::SetRequired { object, entry, .. }
        | Command::SetSupplied { object, entry, .. }
        | Command::SetMax { object, entry, .. }
        | Command::SetFact { object, entry, .. }
        | Command::SetInProcess { object, entry, .. }
        | Command::SetEntryDescription { object, entry, .. }
        | Command::SetFormula { object, entry, .. } => Some((object, entry)),
        _ => None,
    }
}

fn objects(command: &Command) -> Vec<&String> {
    match command {
        Command::AddObject { id, .. } => id.iter().collect(),
        Command::RemoveObject { object }
        | Command::RenameObject { object, .. }
        | Command::MoveObject { object, .. }
        | Command::SetObjectParent { object, .. }
        | Command::SetObjectIcon { object, .. }
        | Command::SetObjectDescription { object, .. }
        | Command::AddMetricEntry { object, .. }
        | Command::ReorderMetricEntry { object, .. } => vec![object],
        Command::Connect {
            from_object,
            to_object,
            ..
        }
        | Command::Disconnect {
            from_object,
            to_object,
            ..
        } => vec![from_object, to_object],
        _ => entry_of(command)
            .map(|(object, _)| object)
            .into_iter()
            .collect(),
    }
}

/// Команда записала число в показатель.
pub(super) fn fact_of(command: &Command) -> Option<String> {
    match command {
        Command::SetValue {
            object,
            entry,
            value,
        }
        | Command::SetSupplied {
            object,
            entry,
            value,
        } if !value.is_null() => Some(origin_key(object, entry)),
        _ => None,
    }
}

/// Обе команды меняют одно и то же поле.
pub(super) fn same_field(one: &Command, other: &Command, values: bool) -> bool {
    use Command::{
        MoveObject, RenameMetricEntry, RenameObject, SetEntryDescription, SetFormula,
        SetObjectDescription, SetRequired, SetSupplied, SetValue,
    };
    match (one, other) {
        (RenameObject { object: a, .. }, RenameObject { object: b, .. })
        | (MoveObject { object: a, .. }, MoveObject { object: b, .. })
        | (SetObjectDescription { object: a, .. }, SetObjectDescription { object: b, .. }) => {
            a == b
        }
        (RenameMetricEntry { .. }, RenameMetricEntry { .. })
        | (SetFormula { .. }, SetFormula { .. })
        | (SetEntryDescription { .. }, SetEntryDescription { .. }) => {
            entry_of(one) == entry_of(other)
        }
        (SetValue { .. }, SetValue { .. })
        | (SetSupplied { .. }, SetSupplied { .. })
        | (SetRequired { .. }, SetRequired { .. }) => values && entry_of(one) == entry_of(other),
        _ => false,
    }
}

/// Описание нескольких правок одного поля: от первого значения к последнему.
pub(super) fn joined(app: &PolygramApp, first: &Command, last: &Command) -> Option<String> {
    match (first, last) {
        (
            Command::SetValue {
                object,
                entry,
                value: old,
            },
            Command::SetValue { value: new, .. },
        )
        | (
            Command::SetSupplied {
                object,
                entry,
                value: old,
            },
            Command::SetSupplied { value: new, .. },
        ) => Some(format!(
            "{}: {} → {}",
            title(app, object, entry),
            shown(app, object, entry, old),
            shown(app, object, entry, new)
        )),
        (
            Command::SetRequired {
                object,
                entry,
                required: old,
            },
            Command::SetRequired { required: new, .. },
        ) => Some(format!(
            "{}, нужно: {} → {}",
            title(app, object, entry),
            shown(app, object, entry, old),
            shown(app, object, entry, new)
        )),
        (Command::RenameObject { name: old, .. }, Command::RenameObject { name: new, .. })
        | (
            Command::RenameMetricEntry { name: old, .. },
            Command::RenameMetricEntry { name: new, .. },
        ) => Some(renamed(old, new)),
        _ => None,
    }
}

fn title(app: &PolygramApp, object: &str, entry: &str) -> String {
    let name = past_entry_name(app.engine.command_journal(), object, entry)
        .filter(|name| !name.is_empty());
    name.unwrap_or_else(|| format!("Показатель {entry}"))
}

fn shown(app: &PolygramApp, object: &str, entry: &str, value: &MetricValue) -> String {
    let hierarchy = app.engine.hierarchy();
    let unit = app.engine.find_entry(object, entry).map(|(_, ix)| {
        hierarchy
            .metric_def(hierarchy.object_metric(ix).metric_def)
            .unit
            .clone()
    });
    with_unit(value, &unit.unwrap_or_default())
}

fn renamed(old: &str, new: &str) -> String {
    format!("Название: «{old}» → «{new}»")
}

/// Объект и слова для человека; `None` — внутреннее действие, которое в истории не нужно.
pub(super) fn describe(
    app: &PolygramApp,
    command: &Command,
    index: usize,
) -> Option<(String, String)> {
    let past = &app.engine.command_journal()[..index];
    let node = |id: &str| {
        let known = app
            .canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .map(|object| object.name.clone());
        known
            .or_else(|| past_name(past, id))
            .unwrap_or_else(|| format!("#{id}"))
    };
    let title = |object: &str, entry: &str| {
        let name = past_entry_name(past, object, entry).filter(|name| !name.is_empty());
        name.unwrap_or_else(|| format!("Показатель {entry}"))
    };
    let shown = |object: &str, entry: &str, value: &MetricValue| shown(app, object, entry, value);
    Some(match command {
        Command::AddObject {
            kind: NodeKind::Container,
            ..
        } => return None,
        Command::AddObject { id, name, kind, .. } => {
            let kind = if *kind == NodeKind::Department {
                "отдел"
            } else {
                "процесс"
            };
            (
                id.clone().unwrap_or_default(),
                format!("Добавлен {kind} «{name}»"),
            )
        }
        Command::RemoveObject { object } => {
            (object.clone(), format!("Удалено: «{}»", node(object)))
        }
        Command::RenameObject { object, name } => (
            object.clone(),
            renamed(&past_name(past, object).unwrap_or_default(), name),
        ),
        Command::MoveObject { object, .. } => (
            object.clone(),
            format!("Передвинуто на карте: «{}»", node(object)),
        ),
        Command::SetObjectParent { object, parent } => {
            let place = parent.as_ref().map_or_else(
                || "вне отделов".to_owned(),
                |parent| format!("в «{}»", node(parent)),
            );
            (
                object.clone(),
                format!("Перенесено {place}: «{}»", node(object)),
            )
        }
        Command::SetObjectIcon { object, .. } => (object.clone(), "Новая иконка".to_owned()),
        Command::SetObjectDescription { object, .. } => {
            (object.clone(), "Изменено описание".to_owned())
        }
        Command::AddMetricEntry {
            object, dir, name, ..
        } => {
            let place = if *dir == Direction::Request {
                "Запрос"
            } else {
                "Результат"
            };
            (
                object.clone(),
                format!("Добавлен показатель в {place}: «{name}»"),
            )
        }
        Command::RemoveMetricEntry { object, entry } => (
            object.clone(),
            format!("Удалён показатель «{}»", title(object, entry)),
        ),
        Command::RenameMetricEntry {
            object,
            entry,
            name,
        } => (object.clone(), renamed(&title(object, entry), name)),
        Command::SetValue {
            object,
            entry,
            value,
        } => {
            let old = past_value(past, object, entry);
            if old == *value {
                return None;
            }
            (
                object.clone(),
                format!(
                    "{}: {} → {}",
                    title(object, entry),
                    shown(object, entry, &old),
                    shown(object, entry, value)
                ),
            )
        }
        Command::SetSupplied {
            object,
            entry,
            value,
        } => {
            let old = past_supply(past, object, entry);
            if old == *value {
                return None;
            }
            (
                object.clone(),
                format!(
                    "{}: {} → {}",
                    title(object, entry),
                    shown(object, entry, &old),
                    shown(object, entry, value)
                ),
            )
        }
        Command::SetRequired {
            object,
            entry,
            required,
        } => {
            let old = past_plan(past, object, entry);
            if old == *required {
                return None;
            }
            (
                object.clone(),
                format!(
                    "{}, нужно: {} → {}",
                    title(object, entry),
                    shown(object, entry, &old),
                    shown(object, entry, required)
                ),
            )
        }
        Command::SetFormula {
            object,
            entry,
            formula,
            ..
        } => {
            let text = if formula.is_empty() {
                "убрана".to_owned()
            } else {
                formula.clone()
            };
            (
                object.clone(),
                format!("{}, формула: {text}", title(object, entry)),
            )
        }
        Command::SetEntryDescription { object, entry, .. } => (
            object.clone(),
            format!("{}: изменено описание", title(object, entry)),
        ),
        Command::Connect {
            from_object,
            to_object,
            ..
        } => (
            from_object.clone(),
            format!("Связь: «{}» → «{}»", node(from_object), node(to_object)),
        ),
        Command::Disconnect {
            from_object,
            to_object,
            ..
        } => (
            from_object.clone(),
            format!(
                "Связь убрана: «{}» → «{}»",
                node(from_object),
                node(to_object)
            ),
        ),
        Command::SetMetricDefKind { .. } => (String::new(), "Новый тип показателя".to_owned()),
        Command::SetMetricDefUnit { unit, .. } => {
            (String::new(), format!("Единица измерения: {unit}"))
        }
        _ => return None,
    })
}

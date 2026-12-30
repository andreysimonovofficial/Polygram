use crate::{
    command::Command,
    error::EngineError,
    types::{Direction, Scope},
};

use super::Engine;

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
        | Command::SetSupplied { object, entry, .. }
        | Command::SetMax { object, entry, .. }
        | Command::RemoveMetricEntry { object, entry }
        | Command::RenameMetricEntry { object, entry, .. }
        | Command::SetEntryDescription { object, entry, .. }
        | Command::SetFormula { object, entry, .. }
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

impl Engine {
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
                        Command::SetFormula { .. }
                            if matches!(error, EngineError::InvalidConnection(_)) =>
                        {
                            warnings.push(format!(
                                "Команда {}: формула ходила по кругу и не восстановлена",
                                index + 1
                            ));
                        }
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
                        | Command::SetSupplied { .. }
                        | Command::SetMax { .. }
                        | Command::SetInProcess { .. }
                        | Command::RemoveMetricEntry { .. }
                        | Command::RenameMetricEntry { .. }
                        | Command::SetEntryDescription { .. }
                        | Command::SetFormula { .. }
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
}

use crate::{
    command::Command,
    commit::finish,
    error::{EngineError, Result},
    types::Scope,
};

use super::Engine;

impl Engine {
    /// Пересчитывает Запросы, время которых наступило. `true` — статусы изменились.
    pub fn tick_time(&mut self) -> bool {
        let changed = self
            .vals
            .mark_due(&self.hier, crate::types::local_clock(chrono::Utc::now()));
        if changed {
            finish(self);
        }
        changed
    }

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
}

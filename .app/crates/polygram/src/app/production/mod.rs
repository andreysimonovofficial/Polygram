//! Шаблонное производство: композиция планировщика, состояния и доказательств.

mod artifact_io;
mod chat;
mod completion;
mod control;
mod folder;
mod model;
mod open_path;
mod packaging;
mod prompt;
mod query;
mod run;
mod scheduler;
mod state;
mod status;
mod template;
mod tour;
mod worker;

pub(crate) use chat::production_start_actions;
pub(crate) use control::ProductionControl;
pub(crate) use model::{ProcessBinding, ProductionKind, ProductionSnapshot};
pub(crate) use state::ProductionState;

use crate::app::{persistence, PolygramApp};
use artifact_io::decode_image;

impl PolygramApp {
    pub(crate) fn tick_production(&mut self) {
        self.tick_tour();
        let mut changed = self.poll_workers();
        changed |= self.start_ready_runs();
        if changed {
            self.sync_canvas_from_engine();
            persistence::save_now(self);
        }
    }
}

#[cfg(test)]
mod tests;

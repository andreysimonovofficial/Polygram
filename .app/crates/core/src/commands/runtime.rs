use crate::{command::Command, engine::Engine, error::Result};

use super::{advance, applied_without_revision};

pub(super) fn try_exec(
    engine: &mut Engine,
    command: &Command,
) -> Option<Result<crate::command::Applied>> {
    match command {
        Command::FitCamera => {
            engine.camera_fit_requested = true;
            Some(Ok(advance(engine)))
        }
        Command::AutoScreenshot { enabled } => {
            engine.auto_screenshot = *enabled;
            Some(Ok(advance(engine)))
        }
        Command::RestartServer
        | Command::ChangePort { .. }
        | Command::Shutdown
        | Command::ReloadConfig => Some(Ok(applied_without_revision())),
        _ => None,
    }
}

use std::time::Duration;

use tanuki::prelude::*;
use tanuki::protocol::ComputerReadiness;
use tanuki::services::{Computer, WorkspaceFiles};
use tanuki::turn::{ControlStopped, HarnessTurn, KeepingExisting};
use tokio::time::sleep;

use crate::record::TurnRecord;

const PAUSE: Duration = Duration::from_secs(1);

pub async fn prepare(turn: &HarnessTurn, record: &TurnRecord<'_>) -> Result<Option<String>> {
    let Some(computer) = turn.computer.as_deref() else {
        return Ok(None);
    };
    let needed = !record.resumable;

    if !needed && turn.prepare.is_empty() {
        return Ok(None);
    }

    match (wait(computer).await?, needed) {
        (Some(reason), true) => Err(ControlStopped::new(reason).into()),
        (Some(reason), false) => Ok(Some(format!("The files of this turn weren't saved: {reason}"))),
        (None, _) => save_files(turn, record).await,
    }
}

async fn wait(computer: &dyn Computer) -> Result<Option<String>> {
    loop {
        match computer.wake().await? {
            ComputerReadiness::Ready => return Ok(None),
            ComputerReadiness::Refused { reason } => return Ok(Some(reason)),
            ComputerReadiness::Starting | ComputerReadiness::Waiting => sleep(PAUSE).await,
        }
    }
}

async fn save_files(turn: &HarnessTurn, record: &TurnRecord<'_>) -> Result<Option<String>> {
    let Some(files) = turn.context.workspace.as_deref() else {
        return Ok(None);
    };
    let keeping = KeepingExisting(files);
    let workspace: &dyn WorkspaceFiles = if record.state.is_null() { files } else { &keeping };
    let mut notes = Vec::new();

    for prepare in &turn.prepare {
        notes.extend(prepare(workspace).await?);
    }

    Ok((!notes.is_empty()).then(|| notes.join("\n\n")))
}

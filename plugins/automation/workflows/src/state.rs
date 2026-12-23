use tanuki::prelude::*;

use crate::errors::WorkflowError;
use crate::events::WorkflowStateUpdated;
use crate::queries;
use crate::schema::{StateDetail, StateName, StateUpdate};

#[derive(Service)]
pub struct WorkflowStates {
    db: Db,
    events: EventSink,
}

impl WorkflowStates {
    pub async fn read(&self, workflow_id: Uuid, bot_id: Uuid, name: StateName) -> Result<StateDetail> {
        let current = queries::find_state(&self.db, workflow_id, bot_id, &name).await?;
        let (value, revision) =
            current.map(|current| (Some(current.value), current.revision)).unwrap_or_default();

        Ok(StateDetail { name, value, revision, conflict: false })
    }

    pub async fn write(&self, workflow_id: Uuid, bot_id: Uuid, change: StateUpdate) -> Result<StateDetail> {
        if queries::find_locked_subscription(&self.db, workflow_id).await?.is_none() {
            return Err(WorkflowError::because("This workflow is no longer active.").into());
        }

        let saved = match change.revision {
            0 => queries::create_state(&self.db, workflow_id, bot_id, &change).await?,
            _ => queries::update_state(&self.db, workflow_id, bot_id, &change).await?,
        };
        let StateUpdate { name, value, .. } = change;
        let Some(revision) = saved else {
            let current = self.read(workflow_id, bot_id, name).await?;
            return Ok(StateDetail { conflict: true, ..current });
        };

        let updated = WorkflowStateUpdated { bot_id, workflow_id, name: name.to_string(), revision };
        self.events.emit(updated).await?;

        Ok(StateDetail { name, value: Some(value.into_inner()), revision, conflict: false })
    }
}

use tanuki::hooks::{Hook, Owner, target_of};
use tanuki::prelude::*;

use crate::gate::{RunningWorkflow, WorkflowGate};
use crate::triggers;

#[async_trait]
pub trait TriggerListener: Owner + Clone {
    const PREFIX: &'static str;

    async fn triggered(&self, workflow: &RunningWorkflow, event: &Occurrence, scope: &Scope) -> Result;
}

pub async fn listen<T: TriggerListener>(listener: &T, db: &Db, event: &Occurrence) -> Result<Vec<Hook>> {
    let started = triggers::list_started(db, event).await?;
    Ok(started.into_iter().map(|workflow_id| start_hook(listener, workflow_id)).collect())
}

pub fn resolve<T: TriggerListener>(listener: &T, name: &str) -> Option<Hook> {
    let workflow_id = target_of(listener, name, T::PREFIX)?;
    Some(start_hook(listener, workflow_id).renamed(name))
}

fn start_hook<T: TriggerListener>(listener: &T, workflow_id: Uuid) -> Hook {
    let name = format!("{}.{}{workflow_id}", listener.name(), T::PREFIX);
    let listener = listener.clone();

    Hook::for_subscription(name, workflow_id, move |event, scope| {
        let listener = listener.clone();

        async move {
            let gate = scope.get::<WorkflowGate>().await?;

            match gate.authorize(workflow_id, &event).await? {
                Some(workflow) => listener.triggered(&workflow, &event, &scope).await,
                None => Ok(()),
            }
        }
    })
}

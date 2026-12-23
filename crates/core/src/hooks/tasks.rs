use tanuki::hooks::Owner;
use tanuki::prelude::*;

use crate::services::task::TaskService;

pub struct TaskHooks;

impl Owner for TaskHooks {
    fn name(&self) -> &str {
        "tasks"
    }
}

#[hooks]
impl TaskHooks {
    #[hook(when = |turn| {
        turn.turn().task_id.is_some() && TurnOutcome::read(turn.occurrence()).is_some()
    })]
    async fn record_result(&self, turn: On<dyn TurnEvent>, tasks: Dep<TaskService>) -> Result {
        match TurnOutcome::read(turn.occurrence()) {
            Some(outcome) => tasks.record(turn.turn(), &outcome).await,
            None => Ok(()),
        }
    }
}

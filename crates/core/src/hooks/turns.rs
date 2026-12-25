use tanuki::Result;
use tanuki::event::{EventSink, On};
use tanuki::events::{BotTurnRequested, HookFailed, TURN_OUTCOMES, WaitEnded};
use tanuki::hooks::{HookContext, Owner, hooks};
use tanuki::scope::Dep;

use crate::services::TurnRunner;

const RUN_TURN: &str = "turns.run_turn";
const BACKGROUND_PRIORITY: u32 = 10;
const TURN_INCOMPLETE: &str = "Something went wrong on my side";
const OUTCOME_UNCERTAIN: &str =
    "An action may already have gone through, so please check before asking again";

pub struct TurnHooks;

impl Owner for TurnHooks {
    fn name(&self) -> &str {
        "turns"
    }
}

#[hooks]
impl TurnHooks {
    #[hook(
        checkpointed,
        silent_failure,
        partition = |event| event.partition(),
        priority = |event| event.background.then_some(BACKGROUND_PRIORITY)
    )]
    async fn run_turn(
        &self,
        request: On<BotTurnRequested>,
        context: HookContext,
        runner: Dep<TurnRunner>,
    ) -> Result {
        if context.events.exists_caused(request.id(), &TURN_OUTCOMES).await? {
            return Ok(());
        }

        runner.run(&request, context.checkpoints()?).await
    }

    #[hook(name = "resume_approval")]
    async fn resume_waiting(&self, ended: On<dyn WaitEnded>, events: EventSink) -> Result {
        events.log().resume(ended.workflow_id(), &ended.topic(), &ended.id().to_string()).await
    }

    #[hook(when = |failure| failure.hook == RUN_TURN)]
    async fn report_failed_turn(&self, failure: On<HookFailed>, events: EventSink) -> Result {
        if events.exists_caused(failure.event_id, &TURN_OUTCOMES).await? {
            return Ok(());
        }

        if let Some(request) = events.get_as::<BotTurnRequested>(failure.event_id).await? {
            let reason = if failure.operation.is_none() { TURN_INCOMPLETE } else { OUTCOME_UNCERTAIN };
            events.emit(request.failed(reason, None, None)).await?;
        }

        Ok(())
    }
}

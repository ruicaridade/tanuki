use chrono::{DateTime, Utc};
use tanuki::clock::{iso_format, utc_now};
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::queries::subscription as subscriptions;
use tanuki::schema::workflow::RUN_GRACE;
use tanuki_schedules::events::ScheduleTriggered;
use tanuki_schedules::schema::ScheduleTiming;
use tanuki_workflows::revisions::WorkflowRevisions;

use crate::events::{RunCheckRequested, ScheduleCheckRequested};

#[derive(Service)]
pub struct Deadlines {
    db: Db,
    events: EventSink,
    revisions: Dep<WorkflowRevisions>,
}

impl Deadlines {
    pub async fn arm(&self, subscription_id: Uuid, previous: Option<DateTime<Utc>>) -> Result {
        let subscription = subscriptions::find_subscription(&self.db, subscription_id).await?;
        let timed = |subscription: &Subscription| subscription.event_type == ScheduleTriggered::NAME;
        let Some(subscription) = subscription.filter(timed) else {
            return Ok(());
        };

        let after = match previous {
            Some(previous) => previous.max(utc_now() - RUN_GRACE),
            None => subscription.created_at,
        };
        self.expect_next(&subscription, after).await
    }

    pub async fn restore(&self) -> Result {
        let now = utc_now();
        let active =
            subscriptions::list_active_subscriptions(&self.db, ScheduleTriggered::NAME, now, None).await?;

        for subscription in active {
            self.expect_next(&subscription, subscription.created_at.max(now - RUN_GRACE)).await?;
        }

        Ok(())
    }

    pub async fn watch_turn(&self, request: &On<BotTurnRequested>) -> Result {
        let Some(workflow_id) = request.subscription_id else {
            return Ok(());
        };
        let workflow = self.revisions.find(workflow_id).await?;
        if workflow.is_none_or(|workflow| workflow.graph.is_none()) {
            return Ok(());
        }

        let origin = self.events.get(request.turn.origin_event_id).await?;
        let conversational =
            |origin: &Occurrence| origin.is::<dyn Conversational>() && !origin.is::<dyn TimedTrigger>();

        match origin.filter(conversational) {
            Some(origin) => self.watch_run(workflow_id, &origin, Some(request.id())).await,
            None => Ok(()),
        }
    }

    pub async fn watch_run(
        &self,
        workflow_id: Uuid,
        origin: &Occurrence,
        request_id: Option<Uuid>,
    ) -> Result {
        let run_id = origin.id();
        let check = RunCheckRequested { workflow_id, run_id, request_id };
        let key = format!("{}:{workflow_id}:{run_id}", RunCheckRequested::NAME);
        self.emit_at(origin.envelope.occurred_at + RUN_GRACE, check.keyed(key)).await
    }

    async fn expect_next(&self, subscription: &Subscription, after: DateTime<Utc>) -> Result {
        if subscription.created_by_user_id.is_none() {
            return Ok(());
        }

        let subscription_id = subscription.id;
        let at = ScheduleTiming::from_filter(&subscription.filter)?.next_after(after)?;
        if at <= after || subscription.expires_at.is_some_and(|expires_at| at >= expires_at) {
            return Ok(());
        }

        let check = ScheduleCheckRequested { subscription_id, at };
        let key = format!("{}:{subscription_id}:{}", ScheduleCheckRequested::NAME, iso_format(&at));
        self.emit_at(at + RUN_GRACE, check.keyed(key).correlated(Uuid::now_v7())).await
    }

    async fn emit_at(&self, moment: DateTime<Utc>, event: impl Emit) -> Result {
        self.events.emit_after((moment - utc_now()).to_std().unwrap_or_default(), event).await?;
        Ok(())
    }
}

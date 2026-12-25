use tanuki::prelude::*;
use tanuki::schema::subscription::SubscriptionOrigin;
use tanuki::services::Author;

use crate::schema::{ScheduleCreate, ScheduleDetail, ScheduleRunCreate, ScheduleRunDetail};
use crate::service::ScheduleService;

pub struct ScheduleTool {
    schedules: Dep<ScheduleService>,
}

#[tools("schedules", external_write = false)]
impl ScheduleTool {
    pub fn new(schedules: Dep<ScheduleService>) -> Self {
        Self { schedules }
    }

    #[tool(
        "Schedule a future model turn only for work that needs reasoning. \
        For a fixed message or dashboard notification use schedule_message if available. \
        Use only for a requested live schedule. For drafts use create_workflow. \
        Never add a timer to a saved workflow. \
        Wake once at run_at (future ISO timestamp with offset, omit cron), \
        or on a recurring five-field cron schedule, e.g. '0 8 * * 1-5' for weekdays at 08:00. \
        Use an IANA timezone (default UTC). Include what to do in instruction. A schedule answers no conversation, so also include the channel \
        to send results to, with its exact address from your context or list_channels. \
        A verification_pending draft is inactive until verification completes. Do not submit it again. \
        Use list_subscriptions to inspect schedules and unsubscribe to cancel.",
        level = Edit
    )]
    async fn schedule_workflow(
        &self,
        context: &ToolContext,
        draft: ScheduleCreate,
    ) -> Result<ScheduleDetail> {
        let author = Author {
            name: context.actor_id.clone(),
            user_id: context.initiator_user_id,
            origin: SubscriptionOrigin::Bot,
        };
        self.schedules.create(&context.bot, draft, &author).await
    }

    #[tool("Queue an extra run of a saved schedule without changing its next run.", level = Edit)]
    async fn run_scheduled_workflow(
        &self,
        context: &ToolContext,
        target: ScheduleRunCreate,
    ) -> Result<ScheduleRunDetail> {
        self.schedules.run_now(&context.bot, target.subscription_id).await
    }
}

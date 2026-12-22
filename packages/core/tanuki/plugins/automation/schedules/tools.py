from typing import ClassVar

from tanuki.plugins.automation.schedules.schema import (
    ScheduleCreate,
    ScheduleDetail,
    ScheduleRunCreate,
    ScheduleRunDetail,
)
from tanuki.plugins.automation.schedules.service import WorkflowScheduleService
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.subscription import SubscriptionOrigin
from tanuki.tools.base import Tool, ToolContext, tool


class ScheduleTool(Tool):
    plugin: ClassVar[str] = "schedules"
    external_write = False

    def __init__(self, schedules: WorkflowScheduleService) -> None:
        self.schedules = schedules

    @tool(
        "Schedule a future model turn only for work that needs reasoning. "
        "For a fixed message or dashboard notification use schedule_message if available. "
        "Use only for a requested live schedule. For drafts use create_workflow. "
        "Never add a timer to a saved workflow. "
        "Wake once at run_at (future ISO timestamp with offset, omit cron), "
        "or on a recurring five-field cron schedule, e.g. '0 8 * * 1-5' for weekdays at 08:00. "
        "Use an IANA timezone (default UTC). Include what to do and where to send results in instruction. "
        "Each schedule has its own private conversation and no automatic reply destination. "
        "A verification_pending draft is inactive until verification completes. Do not submit it again. "
        "Use list_subscriptions to inspect schedules and unsubscribe to cancel.",
        level=BotAccessLevel.EDIT,
    )
    async def schedule_workflow(self, context: ToolContext, draft: ScheduleCreate) -> ScheduleDetail:
        return await self.schedules.create(
            bot=context.bot,
            draft=draft,
            actor_id=context.actor_id,
            user_id=context.initiator_user_id,
            origin=SubscriptionOrigin.BOT,
        )

    @tool("Queue an extra run of a saved schedule without changing its next run.", level=BotAccessLevel.EDIT)
    async def run_scheduled_workflow(
        self, context: ToolContext, target: ScheduleRunCreate
    ) -> ScheduleRunDetail:
        return await self.schedules.run_now(bot=context.bot, subscription_id=target.subscription_id)

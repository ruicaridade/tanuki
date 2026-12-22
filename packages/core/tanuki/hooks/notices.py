from typing import ClassVar

from tanuki.lib.dependencies import AccessDep, BotRegistryDep, NoticeServiceDep
from tanuki.lib.engine.hooks import HookContext, Hooks, hook
from tanuki.schema.events.bot import (
    BotReplyFailed,
    BotSubscriptionCreated,
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnSkipped,
    TurnDelivery,
    TurnSkipReason,
)
from tanuki.schema.events.control import ApprovalRequested, OperationBlocked
from tanuki.schema.events.tanuki import HookFailed

FAILED = "failed"
TURN_FAILED = "Sorry, I couldn't finish that. {reason}."
NOT_STARTED = "Sorry, I couldn't start on that. Something went wrong on my side."
STEP_FAILED = "Sorry, one step of this failed: {step}."
STEP_UNCERTAIN = (
    "I couldn't confirm one step of this: {step}. Please check whether it happened before asking again."
)
REPLY_REFUSED = (
    "Sorry, I couldn't post my reply here. Please ask me again, or ask for a shorter answer if it was long."
)
REPLY_UNCONFIRMED = (
    "I sent a reply, but nothing confirmed that it arrived. If you can't see it, please ask me again."
)
CREATOR_REFUSED = "A run didn't start, because the person who set it up can no longer edit me."
PAUSED = "I'm paused, so I couldn't finish this."
APPROVAL_NEEDED = "I need approval to use {tool} before I can go on. Ask {owners} to approve it in Tanuki."
ADMINS = "a Tanuki admin"


class NoticeHooks(Hooks):
    name: ClassVar[str] = "notices"

    def reported(self, event: HookFailed) -> bool:
        found = self.started.hooks.resolve(name=event.hook)
        return found is None or not found.silent_failure

    @hook(BotSubscriptionCreated, name="remember_home")
    async def remember_home(
        self, event: BotSubscriptionCreated, context: HookContext, notices: NoticeServiceDep
    ) -> None:
        await notices.remember_home(subscription_id=event.subscription_id, created=event)

    @hook(BotTurnFailed, name="report_failed_turn")
    async def report_failed_turn(
        self, event: BotTurnFailed, context: HookContext, notices: NoticeServiceDep
    ) -> None:
        await notices.tell_requester(
            about=event, text=TURN_FAILED.format(reason=event.reason.rstrip(".")), topic=FAILED
        )

    @hook(
        BotTurnSkipped,
        name="report_refused_automation",
        when=lambda event: (
            event.reason is TurnSkipReason.ACCESS_DENIED and event.delivery is TurnDelivery.NONE
        ),
    )
    async def report_refused_automation(
        self, event: BotTurnSkipped, context: HookContext, notices: NoticeServiceDep
    ) -> None:
        if event.subscription_id is not None:
            await notices.tell_home(
                subscription_id=event.subscription_id, about=event, text=CREATOR_REFUSED, topic=FAILED
            )

    @hook(BotReplyFailed, name="report_lost_reply")
    async def report_lost_reply(
        self, event: BotReplyFailed, context: HookContext, notices: NoticeServiceDep
    ) -> None:
        await notices.tell_requester(
            about=event, text=REPLY_UNCONFIRMED if event.uncertain else REPLY_REFUSED, topic=FAILED
        )

    @hook(HookFailed, name="report_failed_hook", accepts=reported)
    async def report_failed_hook(
        self, event: HookFailed, context: HookContext, notices: NoticeServiceDep
    ) -> None:
        failed = await context.store.get_event(db=context.db, event_id=event.event_id)
        declared = self.started.hooks.resolve(name=event.hook)

        if failed is None:
            return

        if declared is not None and declared.subscription_id is not None:
            await notices.tell_subscriber(
                subscription_id=declared.subscription_id, event=failed, text=NOT_STARTED, topic=FAILED
            )
            return

        text = STEP_FAILED if event.operation_id is None else STEP_UNCERTAIN
        await notices.tell_requester(
            about=failed, text=text.format(step=_step(hook_name=event.hook)), topic=FAILED
        )

    @hook(OperationBlocked, name="report_paused")
    async def report_paused(
        self, event: OperationBlocked, context: HookContext, notices: NoticeServiceDep
    ) -> None:
        blocked = (
            None
            if event.causation_id is None
            else await context.store.get_event(db=context.db, event_id=event.causation_id)
        )

        if not isinstance(blocked, BotTurnCompleted) or not blocked.silent:
            await notices.tell_requester(about=event, text=PAUSED, topic=FAILED)

    @hook(ApprovalRequested, name="ask_for_approval")
    async def ask_for_approval(
        self,
        event: ApprovalRequested,
        context: HookContext,
        *,
        notices: NoticeServiceDep,
        bots: BotRegistryDep,
        access: AccessDep,
    ) -> None:
        bot = await bots.find_bot(bot_id=event.bot_id)
        owners = [] if bot is None else await access.owner_emails(bot=bot)

        await notices.tell_requester(
            about=event,
            text=APPROVAL_NEEDED.format(tool=event.tool, owners=" or ".join(owners) or ADMINS),
            topic=f"approval:{event.approval_id}",
        )


def _step(hook_name: str) -> str:
    owner, _, step = hook_name.partition(".")
    return f"{step.replace('_', ' ')} ({owner.replace('_', ' ')})"

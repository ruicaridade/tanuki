from typing import ClassVar, override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.dependencies import NoticeDep
from tanuki.lib.engine.hooks import Hook, HookContext, hook
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.maintenance.dependencies import (
    AuditsDep,
    DeadlinesDep,
    OutagesDep,
    RepairsDep,
    ReviewsDep,
    VerifierDep,
    WatchdogDep,
    get_deadlines,
)
from tanuki.plugins.automation.maintenance.events import (
    REVIEW_ORIGINS,
    ApprovalRequired,
    ExpectationsRequested,
    FailureDetected,
    OutageCheckRequested,
    RecoveryEvent,
    RepairApproved,
    RepairExhausted,
    RepairProposed,
    RepairRequested,
    ReviewExpired,
    RunCheckRequested,
    RunInspected,
    ScheduleCheckRequested,
    SimulationCompleted,
    VerificationInconclusive,
    VerificationRequested,
    WorkflowActivated,
)
from tanuki.plugins.automation.schedules.events import ScheduleTriggered, TimerReviewRequested
from tanuki.plugins.automation.workflows.events import (
    DraftDeleted,
    StepBlocked,
    WorkflowReviewRequested,
)
from tanuki.plugins.automation.workflows.listener import TriggerListener
from tanuki.plugins.automation.workflows.schema import WorkflowGraph
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import (
    BotSubscriptionCreated,
    BotSubscriptionDeleted,
    BotTurnCompleted,
    BotTurnEvent,
    BotTurnFailed,
    BotTurnRequested,
    BotTurnSkipped,
    turn_partition,
)
from tanuki.schema.events.tanuki import HookFailed, TanukiStarted
from tanuki.schema.workflow import TimedTrigger

ACTIVATED = "It passed its checks and is live now."
OWN_REPORTS = ("maintenance.report_", "workflows.report_")


def _answers(event: BotTurnEvent, conversation: str) -> bool:
    return (
        isinstance(event, (BotTurnCompleted, BotTurnFailed, BotTurnSkipped))
        and event.origin_plugin in REVIEW_ORIGINS
        and event.conversation_key.startswith(conversation)
    )


class MaintenanceHooks(TriggerListener):
    trigger_prefix: ClassVar[str] = "watch:"

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        return [] if isinstance(event, Conversational) else await super().match(db=db, event=event)

    @override
    async def triggered(
        self, subscription: Subscription, graph: WorkflowGraph, event: Event, context: HookContext
    ) -> None:
        async with self.inject(provider=get_deadlines, events=context.events) as deadlines:
            await deadlines.watch_run(workflow_id=subscription.id, origin=event)

    @hook(WorkflowReviewRequested, name="accept_workflow")
    async def accept_workflow(
        self, event: WorkflowReviewRequested, context: HookContext, verifier: VerifierDep
    ) -> None:
        await verifier.accept_workflow(event=event)

    @hook(TimerReviewRequested, name="stage_timer")
    async def accept_timer(
        self, event: TimerReviewRequested, context: HookContext, verifier: VerifierDep
    ) -> None:
        await verifier.accept_timer(event=event)

    @hook(
        VerificationRequested,
        name="verify_draft",
        partition=lambda event: turn_partition(
            bot_id=event.incident.bot_id, conversation_key=event.authoring_conversation or str(event.id)
        ),
    )
    async def verify(self, event: VerificationRequested, context: HookContext, verifier: VerifierDep) -> None:
        await verifier.verify(event=event)

    @hook(
        BotTurnEvent,
        name="review_result",
        when=lambda event: _answers(event=event, conversation="review:"),
    )
    async def receive_review(
        self,
        event: BotTurnCompleted | BotTurnFailed | BotTurnSkipped,
        context: HookContext,
        reviews: ReviewsDep,
        verifier: VerifierDep,
        repairs: RepairsDep,
    ) -> None:
        source = await reviews.find_answered(event=event)
        if isinstance(source, RepairRequested):
            await repairs.receive(
                source=source, text=event.text if isinstance(event, BotTurnCompleted) else ""
            )
        elif source is not None:
            await verifier.receive(source=source, event=event)

    @hook(ReviewExpired, name="expire_review")
    async def expire_review(
        self,
        event: ReviewExpired,
        context: HookContext,
        reviews: ReviewsDep,
        verifier: VerifierDep,
        repairs: RepairsDep,
    ) -> None:
        source = await reviews.find_expired(event=event)
        if isinstance(source, ExpectationsRequested):
            await verifier.retry(source=source, reason="Verifier timed out.")
        elif source is not None:
            await repairs.request(incident=source.incident, error="Review turn timed out.")

    @hook(DraftDeleted, name="forget_draft")
    async def forget_draft(self, event: DraftDeleted, context: HookContext, reviews: ReviewsDep) -> None:
        await reviews.forget(workflow_id=event.draft_id)

    @hook(BotSubscriptionDeleted, name="forget_review")
    async def forget_deleted(
        self, event: BotSubscriptionDeleted, context: HookContext, reviews: ReviewsDep
    ) -> None:
        await reviews.forget(workflow_id=event.subscription_id)

    @hook(
        FailureDetected,
        name="begin_repair",
        partition=lambda event: f"availability:{event.incident.workflow_id}",
    )
    async def begin_repair(self, event: FailureDetected, context: HookContext, repairs: RepairsDep) -> None:
        await repairs.begin(event=event)

    @hook(RepairProposed, name="test_proposal")
    async def test_proposal(self, event: RepairProposed, context: HookContext, repairs: RepairsDep) -> None:
        await repairs.consider(event=event)

    @hook(SimulationCompleted, name="apply_verified")
    async def apply_verified(
        self, event: SimulationCompleted, context: HookContext, repairs: RepairsDep
    ) -> None:
        await repairs.conclude(event=event)

    @hook(RepairApproved, name="apply_approved")
    async def apply_approved(self, event: RepairApproved, context: HookContext, repairs: RepairsDep) -> None:
        await repairs.apply_approved(event=event)

    @hook(
        RecoveryEvent,
        name="notify_exhausted",
        when=lambda event: isinstance(event, (RepairExhausted, ApprovalRequired, VerificationInconclusive)),
    )
    async def report_review(
        self,
        event: RepairExhausted | ApprovalRequired | VerificationInconclusive,
        context: HookContext,
        repairs: RepairsDep,
    ) -> None:
        await repairs.report(event=event)

    @hook(WorkflowActivated, name="announce_activation")
    async def announce_activation(
        self, event: WorkflowActivated, context: HookContext, notices: NoticeDep
    ) -> None:
        await notices.tell_home(
            subscription_id=event.incident.workflow_id,
            about=event,
            text=ACTIVATED,
            topic=f"activated:{event.id}",
        )

    @hook(BotSubscriptionCreated, name="watch", when=lambda event: event.event_type == ScheduleTriggered.type)
    async def watch_schedule(
        self, event: BotSubscriptionCreated, context: HookContext, deadlines: DeadlinesDep
    ) -> None:
        await deadlines.arm(subscription_id=event.subscription_id)

    @hook(ScheduleCheckRequested, name="watch_next")
    async def watch_next(
        self, event: ScheduleCheckRequested, context: HookContext, deadlines: DeadlinesDep
    ) -> None:
        await deadlines.arm(subscription_id=event.subscription_id, previous=event.at)

    @hook(TanukiStarted, name="restore_checks")
    async def restore_checks(
        self, event: TanukiStarted, context: HookContext, deadlines: DeadlinesDep
    ) -> None:
        await deadlines.restore()

    @hook(TimedTrigger, name="watch_manual", when=lambda event: event.manual)
    async def watch_manual(self, event: TimedTrigger, context: HookContext, deadlines: DeadlinesDep) -> None:
        await deadlines.watch_run(workflow_id=event.subscription_id, origin=event)

    @hook(
        BotTurnRequested,
        name="watch_conversation",
        when=lambda event: event.subscription_id is not None,
    )
    async def watch_conversation(
        self, event: BotTurnRequested, context: HookContext, deadlines: DeadlinesDep
    ) -> None:
        await deadlines.watch_turn(event=event)

    @hook(ScheduleCheckRequested, name="check_schedule")
    async def check_schedule(
        self, event: ScheduleCheckRequested, context: HookContext, watchdog: WatchdogDep
    ) -> None:
        await watchdog.check_schedule(event=event)

    @hook(RunCheckRequested, name="check_run")
    async def check_run(self, event: RunCheckRequested, context: HookContext, watchdog: WatchdogDep) -> None:
        await watchdog.check_run(event=event)

    @hook(StepBlocked, name="report_blocked")
    async def report_blocked(self, event: StepBlocked, context: HookContext, watchdog: WatchdogDep) -> None:
        await watchdog.report_blocked(event=event)

    @hook(BotTurnFailed, name="report_failed_turn", when=lambda event: event.origin_plugin is not None)
    async def report_failed_turn(
        self, event: BotTurnFailed, context: HookContext, watchdog: WatchdogDep
    ) -> None:
        await watchdog.report_turn(event=event)

    @hook(
        HookFailed,
        name="report_failed_action",
        when=lambda event: not event.hook.startswith(OWN_REPORTS),
    )
    async def report_failed_action(
        self, event: HookFailed, context: HookContext, watchdog: WatchdogDep
    ) -> None:
        await watchdog.report_action(event=event)

    @hook(OutageCheckRequested, name="check_outage")
    async def check_outage(
        self, event: OutageCheckRequested, context: HookContext, outages: OutagesDep
    ) -> None:
        await outages.escalate(event=event)

    @hook(RunInspected, name="resolve_outage", partition=lambda event: f"availability:{event.workflow_id}")
    async def resolve_outage(self, event: RunInspected, context: HookContext, outages: OutagesDep) -> None:
        await outages.resolve(event=event)

    @hook(
        RunInspected,
        name="sample_run",
        when=lambda event: event.priority > 0 or event.comparison is not None,
        partition=lambda event: f"workflow-audits:{event.bot_id}",
    )
    async def sample_run(self, event: RunInspected, context: HookContext, audits: AuditsDep) -> None:
        await audits.sample(event=event)

    @hook(
        BotTurnEvent,
        name="audit_result",
        partition=lambda event: f"workflow-audits:{event.bot_id}",
        when=lambda event: _answers(event=event, conversation="audit:"),
    )
    async def receive_audit(
        self,
        event: BotTurnCompleted | BotTurnFailed | BotTurnSkipped,
        context: HookContext,
        audits: AuditsDep,
    ) -> None:
        await audits.receive(event=event)

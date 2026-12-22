from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventSink
from tanuki.plugins.automation.maintenance import evidence, queries
from tanuki.plugins.automation.maintenance.events import (
    AuditRequested,
    Incident,
    MaintenanceChecked,
    RecoveryEvent,
    RepairApplied,
    RepairVerified,
    ReviewExpired,
    ReviewTurn,
    RunHealthy,
    VerificationInconclusive,
    WorkflowActivated,
)
from tanuki.plugins.automation.maintenance.schema import RunEvidence, Scenario
from tanuki.plugins.automation.workflows.revisions import SavedWorkflow, WorkflowRevisions
from tanuki.plugins.automation.workflows.schema import WorkflowGraph
from tanuki.proto import BotAccessProtocol, SubscriptionManageProtocol
from tanuki.queries.bot import find_bot_by_id
from tanuki.queries.control import find_control
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnFailed, BotTurnSkipped, TurnDelivery
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionFilter,
    SubscriptionOperator,
    SubscriptionOrigin,
)
from tanuki.schema.workflow import RUN_GRACE


class Reviews:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        access: BotAccessProtocol,
        subscriptions: SubscriptionManageProtocol,
        revisions: WorkflowRevisions,
    ) -> None:
        self.db = db
        self.sink = sink
        self.access = access
        self.subscriptions = subscriptions
        self.revisions = revisions

    async def current(self, workflow_id: UUID) -> RecoveryEvent | None:
        review = await self._latest(workflow_id=workflow_id)
        if review is None or review.incident.workflow_id != workflow_id:
            return review

        workflow = await self.revisions.find(workflow_id=workflow_id)
        replaced = workflow is None or workflow.revision_id != review.incident.revision_id
        return None if replaced else review

    async def allowed(self, bot_id: UUID, user_id: UUID, graph: WorkflowGraph | None) -> bool:
        participants = {bot_id, *(step.bot_id for step in graph.agents)} if graph else {bot_id}
        for identifier in participants:
            policy = await find_control(db=self.db, bot_id=identifier)
            if policy and policy.paused:
                return False

        bot = await find_bot_by_id(db=self.db, bot_id=bot_id)
        return bot is not None and await self.access.allows(
            bot=bot, user_id=user_id, level=BotAccessLevel.EDIT
        )

    async def find_current(self, incident: Incident) -> SavedWorkflow | None:
        workflow = await self.revisions.find(workflow_id=incident.workflow_id, lock=True)
        if (
            workflow is None
            or workflow.draft != incident.draft
            or workflow.bot_id != incident.bot_id
            or workflow.user_id != incident.user_id
            or workflow.revision_id != incident.revision_id
            or not await self.allowed(
                bot_id=incident.bot_id, user_id=incident.user_id, graph=incident.original
            )
        ):
            return None
        return workflow

    async def find_maintained(self, incident: Incident) -> SavedWorkflow | None:
        workflow = await self.find_current(incident=incident)
        if (
            workflow is None
            or workflow.expired
            or workflow.origin == SubscriptionOrigin.SYSTEM
            or workflow.graph != incident.original
            or workflow.revision is None
            or not workflow.revision.delegated
            or workflow.revision.bot_id != incident.bot_id
            or workflow.revision.user_id != incident.user_id
        ):
            return None
        return workflow

    async def active(self, event: RecoveryEvent) -> bool:
        if await self.find_maintained(incident=event.incident) is None:
            return False

        return await queries.find_recovery(db=self.db, workflow_id=event.incident.workflow_id) == event.id

    async def move(self, event: RecoveryEvent, *, replaces: UUID | None = None) -> None:
        if replaces is not None:
            await queries.update_recovery(db=self.db, workflow_id=replaces, event_id=event.id)
        await queries.update_recovery(db=self.db, workflow_id=event.incident.workflow_id, event_id=event.id)
        await self.sink.emit(event=event)

    async def forget(self, workflow_id: UUID) -> None:
        review = await self._latest(workflow_id=workflow_id)
        if review and review.incident.workflow_id == workflow_id:
            await queries.delete_recovery(db=self.db, workflow_id=workflow_id, event_id=review.id)

    async def ask(self, event: ReviewTurn) -> None:
        incident = event.incident
        bot = await find_bot_by_id(db=self.db, bot_id=incident.bot_id)
        if not bot:
            return

        await self.subscriptions.ensure_subscription(
            bot=bot,
            draft=SubscriptionCreate(
                event_type=event.type,
                filter=SubscriptionFilter(
                    conditions=[
                        SubscriptionCondition(
                            field="route", operator=SubscriptionOperator.EQUALS, value=event.route
                        )
                    ]
                ),
                delivery=TurnDelivery.NONE,
            ),
            created_by="workflows",
            created_by_user_id=incident.user_id,
            origin=SubscriptionOrigin.SYSTEM,
        )
        if isinstance(event, AuditRequested):
            await self.sink.emit(event=event)
            return

        await self.move(event=event)
        await self.sink.emit(
            event=ReviewExpired(workflow_id=incident.workflow_id, review_id=event.id), delay=RUN_GRACE
        )

    async def find_answered(
        self, event: BotTurnCompleted | BotTurnFailed | BotTurnSkipped
    ) -> ReviewTurn | None:
        source = await self.sink.store.get_event(db=self.db, event_id=event.origin_event_id)
        if not isinstance(source, ReviewTurn) or not await self.active(event=source):
            return None

        usage = None if isinstance(event, BotTurnSkipped) else event.usage
        if usage is None or usage.cost_usd is None:
            return source

        incident = source.incident.model_copy(update={"cost": source.incident.cost + usage.cost_usd})
        return source.model_copy(update={"incident": incident})

    async def find_expired(self, event: ReviewExpired) -> ReviewTurn | None:
        source = await self.current(workflow_id=event.workflow_id)
        if (
            not isinstance(source, ReviewTurn)
            or source.id != event.review_id
            or not await self.active(event=source)
        ):
            return None
        return source

    async def confirm(
        self, review: RecoveryEvent, case: Scenario | None, observed: RunEvidence, run_id: UUID
    ) -> None:
        incident = review.incident
        fixed = (
            isinstance(review, RepairApplied)
            and incident.baseline_failure is not None
            and case is not None
            and bool(case.outputs)
            and evidence.confirms(evidence=observed)
            and (not incident.regressions or case == incident.regressions[0])
        )
        healthy = isinstance(review, (MaintenanceChecked, WorkflowActivated)) or (
            isinstance(review, VerificationInconclusive)
            and evidence.recovered(incident=incident, observed=observed, case=case)
        )
        if fixed:
            await self.move(
                event=RepairVerified(
                    incident=incident,
                    correlation_id=review.chain_id,
                    run_id=run_id,
                    confirmation=observed,
                )
            )
        elif healthy:
            await self.move(
                event=RunHealthy(incident=incident, correlation_id=review.chain_id, run_id=run_id)
            )

    async def _latest(self, workflow_id: UUID) -> RecoveryEvent | None:
        pointer = await queries.find_recovery(db=self.db, workflow_id=workflow_id)
        event = await self.sink.store.get_event(db=self.db, event_id=pointer) if pointer else None
        return event if isinstance(event, RecoveryEvent) else None

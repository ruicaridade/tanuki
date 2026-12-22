from datetime import timedelta
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventStore
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.automation.maintenance import queries
from tanuki.plugins.automation.maintenance.events import (
    ApprovalRequired,
    FailureDetected,
    Incident,
    RecoveryEvent,
    RepairApplied,
    RepairExhausted,
    RepairVerified,
    VerificationInconclusive,
)
from tanuki.plugins.automation.maintenance.outages import Outages
from tanuki.plugins.automation.maintenance.reviews import Reviews
from tanuki.plugins.automation.maintenance.schema import (
    RecoveryDetail,
    RecoveryEntry,
    RepairHistory,
    RepairRecord,
    WorkflowHealthListItem,
)
from tanuki.plugins.automation.workflows.library import WorkflowLibrary
from tanuki.plugins.automation.workflows.revisions import WorkflowRevisions
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.subscription import SubscriptionOrigin

OUTCOMES = (RepairApplied, RepairVerified, RepairExhausted, VerificationInconclusive)


class Reports:
    def __init__(
        self,
        *,
        db: AsyncSession,
        store: EventStore,
        bots: BotRegistryProtocol,
        access: BotAccessProtocol,
        reviews: Reviews,
        outages: Outages,
        library: WorkflowLibrary,
        revisions: WorkflowRevisions,
    ) -> None:
        self.db = db
        self.store = store
        self.bots = bots
        self.access = access
        self.reviews = reviews
        self.outages = outages
        self.library = library
        self.revisions = revisions

    async def history(self, bot: Bot, user: User, visibility: str, workflow_id: UUID | None) -> RepairHistory:
        await self.access.require(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT)

        revision_ids = await self.revisions.list_readable(
            bot_id=bot.id,
            user_id=user.id,
            visibility=[visibility, PUBLIC_MEMORY_ACTOR],
            workflow_id=workflow_id,
        )
        identifiers = await queries.list_repair_records(
            db=self.db, revision_ids=revision_ids, kinds=[kind.type for kind in OUTCOMES]
        )

        latest: dict[UUID, RecoveryEvent] = {}
        for identifier in identifiers:
            event = await self.store.get_event(db=self.db, event_id=identifier)
            if (
                isinstance(event, RecoveryEvent)
                and event.incident.user_id == user.id
                and event.incident.bot_id == bot.id
            ):
                latest.setdefault(event.chain_id, event)
        return RepairHistory(records=[_record(event=event) for event in latest.values()])

    async def recovery(self, user: User, workflow_id: UUID) -> RecoveryDetail | None:
        workflow = await self.revisions.find(workflow_id=workflow_id)
        outage = await self.outages.latest(
            identifier=(workflow.revision_id if workflow else None) or workflow_id
        )
        if outage and outage.incident.user_id != user.id:
            outage = None

        event = await self.reviews.current(workflow_id=workflow_id) or outage
        if event is None or event.incident.user_id != user.id:
            return None

        bot = await self.bots.find_bot(bot_id=event.incident.bot_id)
        if not bot or not await self.access.allows(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT):
            return None

        if event.incident.workflow_id != workflow_id:
            return await self.recovery(user=user, workflow_id=event.incident.workflow_id)

        proposal = event if isinstance(event, ApprovalRequired) else None
        timeline = await queries.list_recovery_events(db=self.db, correlation_id=event.chain_id)
        return RecoveryDetail(
            failed_runs=outage.failed_runs if outage else 0,
            outage_notified=outage.notified if outage else False,
            workflow_id=workflow_id,
            correlation_id=event.chain_id,
            status=event.type,
            attempts=event.incident.attempt,
            cost_usd=event.incident.cost,
            missed=await self._missed(incident=event.incident),
            proposal=proposal.incident.plan if proposal else None,
            approval_id=proposal.id if proposal else None,
            reason=proposal.incident.approval if proposal else None,
            events=[
                RecoveryEntry(event_id=identifier, event_type=kind, occurred_at=occurred)
                for identifier, kind, occurred in timeline
            ],
        )

    async def health(self, user: User, days: int) -> list[WorkflowHealthListItem]:
        workflow_ids = [
            workflow.subscription.id
            for workflow in await self.library.workflows(user=user)
            if workflow.subscription.origin != SubscriptionOrigin.SYSTEM
        ]
        if not workflow_ids:
            return []

        recorded = await self.library.families(user=user, workflow_ids=workflow_ids)
        families = {str(family_id): workflow_id for family_id, workflow_id in recorded.items()}
        since = utc_now() - timedelta(days=days)
        counts = await queries.list_health_counts(
            db=self.db, user_id=user.id, families=list(families), since=since
        )
        costs = await queries.list_health_costs(
            db=self.db, user_id=user.id, families=list(families), since=since
        )

        spending = {row["family"]: row for row in costs}
        items: list[WorkflowHealthListItem] = []
        for row in counts:
            values = {**row, **spending.get(row["family"], {})}
            workflow_id = families[values.pop("family")]
            items.append(WorkflowHealthListItem.model_validate({"workflow_id": workflow_id, **values}))
        return items

    async def _missed(self, incident: Incident) -> list[str]:
        failures = await queries.list_incidents(
            db=self.db, family_id=incident.family_id or incident.workflow_id, kinds=[FailureDetected.type]
        )
        events = [await self.store.get_event(db=self.db, event_id=identifier) for identifier in failures]
        return [
            f"{event.incident.occurrence} · {event.incident.failure}"
            for event in events
            if isinstance(event, FailureDetected) and event.incident.user_id == incident.user_id
        ]


def _record(event: RecoveryEvent) -> RepairRecord:
    incident = event.incident
    return RepairRecord(
        workflow_id=incident.workflow_id,
        title=incident.title,
        revision_id=incident.revision_id,
        outcome=event.type,
        occurrence=incident.occurrence,
        failure=incident.baseline_failure or incident.failure,
        attempts=incident.attempt,
        history=incident.history[-5:],
    )

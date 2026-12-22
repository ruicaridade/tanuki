from datetime import timedelta
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.automation.maintenance import queries
from tanuki.plugins.automation.maintenance.events import (
    ApprovalRequired,
    FailureDetected,
    Incident,
    OutageUpdated,
    RecoveryEvent,
    RepairApplied,
    RepairApproved,
    RepairExhausted,
    RepairVerified,
    VerificationInconclusive,
    VerificationRequested,
)
from tanuki.plugins.automation.maintenance.schema import (
    RecoveryDetail,
    RecoveryEntry,
    RepairHistory,
    RepairRecord,
    WorkflowHealthListItem,
)
from tanuki.plugins.automation.schedules.events import TimerReviewRequested
from tanuki.plugins.automation.workflows import revisions
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.queries import (
    create_definition,
    find_definition,
    find_revision,
    find_subscription_for_update,
)
from tanuki.plugins.automation.workflows.schema import (
    Automation,
    WorkflowCreate,
)
from tanuki.plugins.automation.workflows.service import WorkflowService
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol
from tanuki.queries.user import find_user
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    BotTurnRequested,
)
from tanuki.schema.subscription import (
    SubscriptionDetail,
    SubscriptionOrigin,
)


class MaintenanceService:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        bots: BotRegistryProtocol,
        access: BotAccessProtocol,
        workflows: WorkflowService,
    ) -> None:
        self.db = db
        self.sink = sink
        self.bots = bots
        self.access = access
        self.workflows = workflows

    async def verify(self, workflow_id: UUID) -> None:
        if await queries.find_recovery(db=self.db, workflow_id=workflow_id):
            raise InvalidWorkflowError(detail="Verification already requested for this revision.")

        await self._request_verification(workflow_id=workflow_id, request=self.sink.cause)

    async def stage_timer(self, event: TimerReviewRequested) -> None:
        source = (
            await self.sink.store.get_event(db=self.db, event_id=event.causation_id)
            if event.causation_id
            else None
        )
        user = await find_user(db=self.db, user_id=event.user_id)

        if (
            user is None
            or not isinstance(source, BotTurnRequested)
            or source.initiator_user_id != event.user_id
            or source.bot_id != event.bot_id
        ):
            return

        plan = WorkflowCreate(title="Scheduled turn", draft=True, subscription=event.subscription)
        await create_definition(
            db=self.db,
            bot_id=event.bot_id,
            subscription=SubscriptionDetail(
                id=event.draft_id,
                created_at=event.occurred_at,
                created_by=user.actor_id,
                origin=SubscriptionOrigin.BOT,
                **event.subscription.model_dump(),
            ),
            definition=plan,
        )
        await revisions.record(
            db=self.db,
            sink=self.sink,
            workflow_id=event.draft_id,
            bot_id=event.bot_id,
            user_id=event.user_id,
            plan=plan,
            origin=SubscriptionOrigin.BOT,
            cause=source,
        )
        await self._request_verification(workflow_id=event.draft_id, request=source)

    async def _request_verification(self, workflow_id: UUID, request: Event | None) -> None:
        definition = await find_definition(db=self.db, subscription_id=workflow_id)
        revision = await find_revision(db=self.db, workflow_id=workflow_id)
        if definition is None or revision is None:
            raise InvalidWorkflowError()

        draft = definition.draft is not None
        base = Automation.from_plan(plan=WorkflowCreate.model_validate_json(revision.plan))
        event = VerificationRequested(
            authoring_conversation=request.conversation_key
            if isinstance(request, BotTurnRequested)
            else None,
            correlation_id=uuid7(),
            incident=Incident(
                workflow_id=workflow_id,
                bot_id=revision.bot_id,
                user_id=revision.user_id,
                title=definition.title,
                occurrence="activation" if draft else f"maintenance:{revision.id}",
                draft=draft,
                failure="Verification before activation failed." if draft else "Maintenance check failed.",
                original=definition.graph,
                candidate=definition.graph,
                intent="\n".join(revision.requests),
                revision_id=revision.id,
                family_id=revision.family_id,
                base=base,
                plan=base,
                initial=True,
            ),
        )
        await queries.update_recovery(db=self.db, workflow_id=workflow_id, event_id=event.id)
        await self.sink.emit(event=event)

    async def repair_history(
        self, bot: Bot, user: User, visibility: str, workflow_id: UUID | None
    ) -> RepairHistory:
        await self.access.require(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT)
        identifiers = await queries.list_repair_records(
            db=self.db,
            bot_id=bot.id,
            user_id=user.id,
            visibility=[visibility, PUBLIC_MEMORY_ACTOR],
            workflow_id=workflow_id,
            kinds=[
                RepairApplied.type,
                RepairVerified.type,
                RepairExhausted.type,
                VerificationInconclusive.type,
            ],
        )
        records: list[RepairRecord] = []
        seen: set[UUID] = set()
        for identifier in identifiers:
            event = await self.sink.store.get_event(db=self.db, event_id=identifier)
            if not isinstance(event, RecoveryEvent) or event.chain_id in seen:
                continue
            item = event.incident
            if item.user_id != user.id or item.bot_id != bot.id:
                continue
            seen.add(event.chain_id)
            records.append(
                RepairRecord(
                    workflow_id=item.workflow_id,
                    title=item.title,
                    revision_id=item.revision_id,
                    outcome=event.type,
                    occurrence=item.occurrence,
                    failure=item.baseline_failure or item.failure,
                    attempts=item.attempt,
                    history=item.history[-5:],
                )
            )
        return RepairHistory(records=records)

    async def approve(self, user: User, workflow_id: UUID, approval_id: UUID) -> None:
        await find_subscription_for_update(db=self.db, subscription_id=workflow_id)
        await find_definition(db=self.db, subscription_id=workflow_id, lock=True)
        pointer = await queries.find_recovery(db=self.db, workflow_id=workflow_id)
        proposal = await self.sink.store.get_event(db=self.db, event_id=approval_id)
        if (
            pointer != approval_id
            or not isinstance(proposal, ApprovalRequired)
            or proposal.incident.user_id != user.id
            or proposal.incident.workflow_id != workflow_id
        ):
            raise InvalidWorkflowError(detail="This review is no longer available.")
        bot = await self.bots.find_bot(bot_id=proposal.incident.bot_id)
        if not bot:
            raise InvalidWorkflowError()
        await self.access.require(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT)
        approved = RepairApproved(
            incident=proposal.incident, causation_id=proposal.id, correlation_id=proposal.chain_id
        )
        await queries.update_recovery(db=self.db, workflow_id=workflow_id, event_id=approved.id)
        await self.sink.emit(event=approved)

    async def _missed(self, incident: Incident) -> list[str]:
        failures = await queries.list_incidents(
            db=self.db, family_id=incident.family_id or incident.workflow_id, kinds=[FailureDetected.type]
        )
        occurrences: list[str] = []
        for identifier in failures:
            event = await self.sink.store.get_event(db=self.db, event_id=identifier)
            if isinstance(event, FailureDetected) and event.incident.user_id == incident.user_id:
                occurrences.append(f"{event.incident.occurrence} · {event.incident.failure}")
        return occurrences

    async def recovery(self, user: User, workflow_id: UUID) -> RecoveryDetail | None:
        identifier = await queries.find_recovery(db=self.db, workflow_id=workflow_id)
        revision = await find_revision(db=self.db, workflow_id=workflow_id)
        pointer = await queries.find_outage(db=self.db, identifier=revision.id if revision else workflow_id)
        outage = await self.sink.store.get_event(db=self.db, event_id=pointer) if pointer else None
        if not isinstance(outage, OutageUpdated) or outage.incident.user_id != user.id:
            outage = None
        event = await self.sink.store.get_event(db=self.db, event_id=identifier) if identifier else outage
        if not isinstance(event, RecoveryEvent) or event.incident.user_id != user.id:
            return None
        bot = await self.bots.find_bot(bot_id=event.incident.bot_id)
        if not bot or not await self.access.allows(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT):
            return None
        if event.incident.workflow_id != workflow_id:
            return await self.recovery(user=user, workflow_id=event.incident.workflow_id)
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
            proposal=event.incident.plan if isinstance(event, ApprovalRequired) else None,
            approval_id=event.id if isinstance(event, ApprovalRequired) else None,
            reason=event.incident.approval if isinstance(event, ApprovalRequired) else None,
            events=[
                RecoveryEntry(event_id=identifier, event_type=kind, occurred_at=occurred)
                for identifier, kind, occurred in timeline
            ],
        )

    async def health(self, user: User, days: int) -> list[WorkflowHealthListItem]:
        workflows = await self.workflows.workflows(user=user)
        identifiers = [
            flow.subscription.id
            for flow in workflows
            if flow.subscription.origin != SubscriptionOrigin.SYSTEM
        ]
        if not identifiers:
            return []
        families = {str(identifier): identifier for identifier in identifiers}
        for identifier, family in await queries.list_workflow_families(
            db=self.db, user_id=user.id, workflow_ids=identifiers
        ):
            families[str(family)] = identifier

        since = utc_now() - timedelta(days=days)
        counts = await queries.list_health_counts(
            db=self.db, user_id=user.id, families=list(families), since=since
        )
        costs = await queries.list_health_costs(
            db=self.db, user_id=user.id, families=list(families), since=since
        )
        spending = {row["family"]: row for row in costs}
        result: list[WorkflowHealthListItem] = []
        for row in counts:
            family = row["family"]
            values = {**row, **spending.get(family, {})}
            del values["family"]
            result.append(WorkflowHealthListItem.model_validate({"workflow_id": families[family], **values}))
        return result

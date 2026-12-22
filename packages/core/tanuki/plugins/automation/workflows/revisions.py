from collections.abc import Sequence
from dataclasses import dataclass
from datetime import datetime
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.plugins.automation.workflows import queries
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.models import WorkflowRevision
from tanuki.plugins.automation.workflows.schema import WorkflowCreate, WorkflowGraph, WorkflowSave
from tanuki.queries.subscription import find_subscription
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnRequested
from tanuki.schema.subscription import SubscriptionFilter, SubscriptionOrigin

UNTITLED = "Scheduled turn"


@dataclass(frozen=True, kw_only=True)
class SavedWorkflow:
    id: UUID
    bot_id: UUID
    user_id: UUID | None
    title: str
    draft: bool
    origin: SubscriptionOrigin
    event_type: str
    filter: SubscriptionFilter
    expires_at: datetime | None
    graph: WorkflowGraph | None
    revision: WorkflowRevision | None

    @property
    def expired(self) -> bool:
        return not self.draft and self.expires_at is not None and self.expires_at <= utc_now()

    @property
    def revision_id(self) -> UUID | None:
        return self.revision.id if self.revision else None

    @property
    def family_id(self) -> UUID:
        return self.revision.family_id if self.revision else self.id


class WorkflowRevisions:
    def __init__(self, *, db: AsyncSession, sink: EventSink) -> None:
        self.db = db
        self.sink = sink

    async def find(self, workflow_id: UUID, *, lock: bool = False) -> SavedWorkflow | None:
        find_live = queries.find_subscription_for_update if lock else find_subscription
        live = await find_live(db=self.db, subscription_id=workflow_id)
        definition = await queries.find_definition(
            db=self.db, subscription_id=workflow_id, lock=lock and live is None
        )
        draft = definition.draft if definition else None
        saved = live or draft
        if saved is None:
            return None

        revision = await queries.find_revision(db=self.db, workflow_id=workflow_id)
        if live is not None:
            bot_id, user_id = live.bot_id, live.created_by_user_id
        elif revision is not None:
            bot_id, user_id = revision.bot_id, revision.user_id
        else:
            return None

        return SavedWorkflow(
            id=workflow_id,
            bot_id=bot_id,
            user_id=user_id,
            title=definition.title if definition else UNTITLED,
            draft=live is None,
            origin=saved.origin,
            event_type=saved.event_type,
            filter=saved.filter,
            expires_at=saved.expires_at,
            graph=definition.graph if definition else None,
            revision=revision,
        )

    async def list_readable(
        self, *, bot_id: UUID, user_id: UUID, visibility: list[str], workflow_id: UUID | None
    ) -> Sequence[UUID]:
        return await queries.list_readable_revisions(
            db=self.db, bot_id=bot_id, user_id=user_id, visibility=visibility, workflow_id=workflow_id
        )

    async def record(
        self,
        *,
        workflow_id: UUID,
        bot_id: UUID,
        user_id: UUID,
        plan: WorkflowCreate,
        origin: SubscriptionOrigin,
        cause: Event | None,
    ) -> WorkflowRevision:
        prior = await queries.find_revision(db=self.db, workflow_id=plan.replaces) if plan.replaces else None
        if (
            isinstance(plan, WorkflowSave)
            and plan.revision_id
            and (not prior or prior.id != plan.revision_id)
        ):
            raise InvalidWorkflowError(detail="This workflow changed. Reload it before saving.")
        if prior and (prior.user_id != user_id or prior.bot_id != bot_id):
            prior = None

        requests = list(prior.requests) if prior else []
        visibility = prior.visibility if prior else None

        if (
            isinstance(cause, BotTurnRequested)
            and cause.initiator_user_id == user_id
            and not cause.background
            and visibility in (None, cause.memory_actor_id)
        ):
            visibility = cause.memory_actor_id
            requests = await self._add_requests(known=requests, cause=cause, user_id=user_id)

        delegated = origin == SubscriptionOrigin.BOT and bool(requests) and (not prior or prior.delegated)
        if (
            isinstance(plan, WorkflowSave)
            and origin == SubscriptionOrigin.USER
            and plan.maintenance == "automatic"
        ):
            goal = (plan.maintenance_goal or "").strip()
            if not goal:
                raise InvalidWorkflowError(detail="Describe what the bot should maintain.")
            if goal != "\n".join(requests).strip():
                requests = [goal]
                visibility = None
            delegated = True

        revision = WorkflowRevision(
            workflow_id=workflow_id,
            family_id=prior.family_id if prior else workflow_id,
            bot_id=bot_id,
            user_id=user_id,
            visibility=visibility,
            requests=requests,
            plan=plan.model_dump_json(),
            delegated=delegated,
        )
        await queries.create_revision(db=self.db, revision=revision)
        return revision

    async def _add_requests(self, known: list[str], cause: BotTurnRequested, user_id: UUID) -> list[str]:
        requests = list(known)
        identifiers = await queries.list_request_events(db=self.db, request=cause, user_id=user_id)
        for identifier in reversed(identifiers or [cause.id]):
            turn = (
                cause
                if identifier == cause.id
                else await self.sink.store.get_event(db=self.db, event_id=identifier)
            )
            if not isinstance(turn, BotTurnRequested) or turn.background:
                continue
            source = await self.sink.store.get_event(db=self.db, event_id=turn.origin_event_id)
            text = getattr(source, "text", None)
            if isinstance(text, str) and text.strip() and text not in requests:
                requests.append(text)
        return requests

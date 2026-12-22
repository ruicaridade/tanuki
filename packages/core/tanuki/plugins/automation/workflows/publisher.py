from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import SubscriptionNotFoundError, SubscriptionRefusedError
from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.models.user import User
from tanuki.plugins.automation.workflows import queries
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.events import DraftDeleted, StepReady, WorkflowSaved
from tanuki.plugins.automation.workflows.library import WorkflowLibrary
from tanuki.plugins.automation.workflows.models import WorkflowRevision
from tanuki.plugins.automation.workflows.revisions import UNTITLED, WorkflowRevisions
from tanuki.plugins.automation.workflows.safeguard import WorkflowSafeguard
from tanuki.plugins.automation.workflows.schema import (
    Automation,
    SubscriptionDraft,
    WorkflowCreate,
    WorkflowDetail,
    WorkflowGraph,
)
from tanuki.plugins.automation.workflows.validation import ValidWorkflow, WorkflowValidator
from tanuki.proto import NoticeProtocol, SubscriptionManageProtocol
from tanuki.queries.subscription import update_subscription_home
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import TurnDelivery
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionDetail,
    SubscriptionFilter,
    SubscriptionOperator,
    SubscriptionOrigin,
)


class WorkflowPublisher:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        subscriptions: SubscriptionManageProtocol,
        library: WorkflowLibrary,
        validator: WorkflowValidator,
        revisions: WorkflowRevisions,
        safeguard: WorkflowSafeguard,
        notices: NoticeProtocol,
    ) -> None:
        self.db = db
        self.sink = sink
        self.subscriptions = subscriptions
        self.library = library
        self.validator = validator
        self.revisions = revisions
        self.safeguard = safeguard
        self.notices = notices

    async def publish(
        self, bot: Bot, user: User, draft: WorkflowCreate, origin: SubscriptionOrigin
    ) -> WorkflowDetail:
        valid = await self.validator.check(bot=bot, user=user, draft=draft, origin=origin)

        replaced = await self._replace_draft(draft=draft, agents=valid.agents)
        subscription: Subscription | SubscriptionDraft
        if draft.draft:
            subscription = await self._reserve(user=user, draft=draft, origin=origin, replaced=replaced)
        else:
            subscription = await self._activate(
                bot=bot, user=user, draft=draft, origin=origin, replaced=replaced, valid=valid
            )

        await queries.create_definition(
            db=self.db, bot_id=bot.id, subscription=subscription, definition=draft
        )
        revision = await self.revisions.record(
            workflow_id=subscription.id,
            bot_id=bot.id,
            user_id=user.id,
            plan=draft,
            origin=origin,
            cause=self.sink.cause,
        )
        await self.sink.emit(
            event=WorkflowSaved(
                bot_id=bot.id, subscription_id=subscription.id, user_id=user.id, draft=draft.draft
            )
        )

        return WorkflowDetail(
            revision_id=revision.id,
            maintenance=self.safeguard.maintenance(revision=revision),
            draft=draft.draft,
            bot_id=bot.id,
            subscription=SubscriptionDetail.model_validate(subscription),
            layout=draft,
            simulation=valid.simulation,
        )

    async def revise(
        self, bot: Bot, user: User, workflow_id: UUID, revision_id: UUID, plan: Automation
    ) -> WorkflowDetail:
        previous = await queries.find_revision(db=self.db, workflow_id=workflow_id)
        if (
            not previous
            or previous.id != revision_id
            or not previous.delegated
            or previous.user_id != user.id
            or previous.bot_id != bot.id
        ):
            raise InvalidWorkflowError()

        draft = plan.replace(plan=previous.workflow, workflow_id=workflow_id)
        saved = await self.publish(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.BOT)
        if workflow_id != saved.subscription.id:
            await queries.update_revision_state(
                db=self.db, previous=workflow_id, replacement=saved.subscription.id
            )
        return saved

    async def stage(
        self,
        *,
        draft_id: UUID,
        bot_id: UUID,
        user: User,
        subscription: SubscriptionCreate,
        created_at: datetime,
        cause: Event,
    ) -> WorkflowRevision:
        plan = WorkflowCreate(title=UNTITLED, draft=True, subscription=subscription)
        await queries.create_definition(
            db=self.db,
            bot_id=bot_id,
            subscription=SubscriptionDraft(
                id=draft_id,
                created_at=created_at,
                created_by=user.actor_id,
                origin=SubscriptionOrigin.BOT,
                home=await self.notices.find_home(created=cause),
                **subscription.model_dump(),
            ),
            definition=plan,
        )
        return await self.revisions.record(
            workflow_id=draft_id,
            bot_id=bot_id,
            user_id=user.id,
            plan=plan,
            origin=SubscriptionOrigin.BOT,
            cause=cause,
        )

    async def discard(self, bot: Bot, user: User, draft_id: UUID) -> None:
        definition = await queries.find_definition(db=self.db, subscription_id=draft_id, lock=True)
        editable = await self.library.editable(user=user)
        if (
            not definition
            or not definition.draft
            or definition.bot_id != bot.id
            or not _controls(agents=editable, graph=definition.graph)
        ):
            raise SubscriptionNotFoundError(subscription_id=draft_id)

        await queries.delete_definition(db=self.db, subscription_id=draft_id)
        await self.sink.emit(event=DraftDeleted(bot_id=bot.id, draft_id=draft_id, user_id=user.id))

    async def _replace_draft(
        self, draft: WorkflowCreate, agents: dict[UUID, Bot]
    ) -> SubscriptionDraft | None:
        if not draft.replaces:
            return None

        existing = await queries.find_definition(db=self.db, subscription_id=draft.replaces, lock=True)
        if not existing or not existing.draft:
            return None

        if (
            (existing.graph is None) != (draft.graph is None)
            or existing.bot_id not in agents
            or not _controls(agents=agents, graph=existing.graph)
        ):
            raise InvalidWorkflowError()

        await queries.delete_definition(db=self.db, subscription_id=draft.replaces)
        return existing.draft

    async def _reserve(
        self,
        user: User,
        draft: WorkflowCreate,
        origin: SubscriptionOrigin,
        replaced: SubscriptionDraft | None,
    ) -> SubscriptionDraft:
        if draft.replaces and replaced is None:
            raise InvalidWorkflowError()

        home = replaced.home if replaced else None
        if home is None and self.sink.cause is not None:
            home = await self.notices.find_home(created=self.sink.cause)

        return SubscriptionDraft(
            id=draft.replaces or uuid7(),
            origin=replaced.origin if replaced else origin,
            created_by=user.actor_id,
            created_at=utc_now(),
            home=home,
            **draft.subscription.model_dump(),
        )

    async def _activate(
        self,
        *,
        bot: Bot,
        user: User,
        draft: WorkflowCreate,
        origin: SubscriptionOrigin,
        replaced: SubscriptionDraft | None,
        valid: ValidWorkflow,
    ) -> Subscription:
        origin = replaced.origin if replaced else origin
        home = replaced.home if replaced else None

        if draft.replaces and replaced is None:
            previous = await self._find_replaced(workflow_id=draft.replaces, bot=bot, agents=valid.agents)
            definition = await queries.find_definition(db=self.db, subscription_id=previous.id)
            graph = definition.graph if definition else None
            if graph and (not draft.graph or not _controls(agents=valid.agents, graph=graph)):
                raise InvalidWorkflowError()

            origin = previous.origin
            home = previous.home
            if _unchanged(previous=previous, graph=graph, bot=bot, user=user, draft=draft):
                await queries.delete_definition(db=self.db, subscription_id=previous.id)
                return previous

            await self.subscriptions.unsubscribe(
                bot=valid.agents.get(previous.bot_id, bot),
                subscription_id=previous.id,
                deleted_by=user.actor_id,
                deleted_by_user_id=user.id,
            )

        signal = valid.signal is not None
        create = self.subscriptions.create_managed_subscription if signal else self.subscriptions.subscribe
        subscription = await create(
            bot=bot,
            draft=draft.subscription,
            created_by=user.actor_id,
            created_by_user_id=user.id,
            origin=origin,
        )
        if home is not None:
            await update_subscription_home(db=self.db, subscription=subscription, home=home)

        if draft.graph is not None:
            await self._register_steps(
                graph=draft.graph, subscription=subscription, agents=valid.agents, signal=signal
            )
        return subscription

    async def _find_replaced(self, workflow_id: UUID, bot: Bot, agents: dict[UUID, Bot]) -> Subscription:
        previous = await queries.find_subscription_for_update(db=self.db, subscription_id=workflow_id)
        if (
            previous is None
            or previous.event_type == StepReady.type
            or (previous.bot_id != bot.id and previous.bot_id not in agents)
        ):
            raise SubscriptionNotFoundError(subscription_id=workflow_id)

        if previous.origin == SubscriptionOrigin.SYSTEM:
            raise SubscriptionRefusedError(reason="System rules are read-only.")

        return previous

    async def _register_steps(
        self, graph: WorkflowGraph, subscription: Subscription, agents: dict[UUID, Bot], signal: bool
    ) -> None:
        for step in graph.agents:
            if not signal and not graph.direct and step == graph.roots[0]:
                continue

            condition = SubscriptionCondition(
                field="route", operator=SubscriptionOperator.EQUALS, value=f"{subscription.id}:{step.id}"
            )
            await self.subscriptions.ensure_subscription(
                bot=agents[step.bot_id],
                draft=SubscriptionCreate(
                    event_type=StepReady.type,
                    filter=SubscriptionFilter(conditions=[condition]),
                    instruction=step.instruction,
                    delivery=TurnDelivery.NONE,
                    expires_at=subscription.expires_at,
                ),
                origin=subscription.origin,
                created_by=subscription.created_by,
                created_by_user_id=subscription.created_by_user_id,
            )


def _controls(agents: dict[UUID, Bot], graph: WorkflowGraph | None) -> bool:
    return graph is None or all(step.bot_id in agents for step in graph.agents)


def _unchanged(
    *,
    previous: Subscription,
    graph: WorkflowGraph | None,
    bot: Bot,
    user: User,
    draft: WorkflowCreate,
) -> bool:
    requested = draft.subscription
    return (
        (draft.graph is None if graph is None else bool(draft.graph and graph.same_plan(other=draft.graph)))
        and previous.bot_id == bot.id
        and previous.created_by_user_id == user.id
        and previous.event_type == requested.event_type
        and previous.filter == requested.filter
        and previous.instruction == requested.instruction
        and previous.delivery == requested.delivery
        and previous.expires_at == requested.expires_at
    )

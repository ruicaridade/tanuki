from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import SubscriptionNotFoundError
from tanuki.lib.engine.events import EventSink
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.automation.workflows import queries
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.library import describe
from tanuki.plugins.automation.workflows.publisher import WorkflowPublisher
from tanuki.plugins.automation.workflows.revisions import WorkflowRevisions
from tanuki.plugins.automation.workflows.safeguard import WorkflowSafeguard
from tanuki.plugins.automation.workflows.schema import (
    WorkflowCreate,
    WorkflowDetail,
    WorkflowPlan,
    WorkflowSave,
)
from tanuki.plugins.automation.workflows.validation import WorkflowValidator
from tanuki.schema.events.bot import BotTurnRequested
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionOrigin


class WorkflowService:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        validator: WorkflowValidator,
        publisher: WorkflowPublisher,
        revisions: WorkflowRevisions,
        safeguard: WorkflowSafeguard,
    ) -> None:
        self.db = db
        self.sink = sink
        self.validator = validator
        self.publisher = publisher
        self.revisions = revisions
        self.safeguard = safeguard

    async def save(self, bot: Bot, user: User, draft: WorkflowSave) -> WorkflowDetail:
        if draft.maintenance == "automatic" and not self.safeguard.available:
            raise InvalidWorkflowError(detail="Enable maintenance before turning on automatic maintenance.")

        saved = await self.publisher.publish(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.USER)
        if saved.maintenance == "manual":
            return saved

        saved = saved.model_copy(update={"maintenance_goal": (draft.maintenance_goal or "").strip()})
        return saved if saved.draft else await self.safeguard.request_review(detail=saved)

    async def create_for_bot(self, bot: Bot, user: User, plan: WorkflowPlan) -> WorkflowDetail:
        await self.validator.check_plan(bot=bot, user=user, plan=plan)

        draft = plan.workflow()
        if not plan.activate or not self.safeguard.requires_review(graph=plan.graph):
            return await self.publisher.publish(
                bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.BOT
            )

        held = draft.model_copy(update={"draft": True})
        saved = await self.publisher.publish(bot=bot, user=user, draft=held, origin=SubscriptionOrigin.BOT)
        return await self.safeguard.request_review(detail=saved)

    async def activate_for_bot(self, bot: Bot, user: User, draft_id: UUID) -> WorkflowDetail:
        saved = await queries.find_definition(db=self.db, subscription_id=draft_id, lock=True)
        if (
            not saved
            or not saved.draft
            or not saved.graph
            or saved.bot_id != bot.id
            or saved.draft.origin != SubscriptionOrigin.BOT
            or saved.draft.created_by != user.actor_id
        ):
            raise SubscriptionNotFoundError(subscription_id=draft_id)

        reviewed = self.safeguard.requires_review(graph=saved.graph)
        if reviewed:
            await self.safeguard.refuse_repeat(workflow_id=draft_id)
        if isinstance(self.sink.cause, BotTurnRequested):
            await self._record_activation(bot=bot, user=user, draft_id=draft_id, request=self.sink.cause)
        if reviewed:
            detail = describe(bot_id=bot.id, subscription=saved.draft, definition=saved)
            return await self.safeguard.request_review(detail=detail)

        graph = saved.graph
        draft = WorkflowCreate(
            title=saved.title,
            graph=graph,
            replaces=draft_id,
            subscription=SubscriptionCreate(
                event_type=saved.draft.event_type,
                filter=saved.draft.filter,
                instruction=graph.roots[0].instruction if graph.roots else saved.draft.instruction,
                delivery=saved.draft.delivery,
                expires_at=saved.draft.expires_at,
            ),
        )
        return await self.publisher.publish(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.BOT)

    async def _record_activation(
        self, bot: Bot, user: User, draft_id: UUID, request: BotTurnRequested
    ) -> None:
        revision = await queries.find_revision(db=self.db, workflow_id=draft_id)
        if not revision or not revision.delegated or revision.visibility != request.memory_actor_id:
            raise InvalidWorkflowError(detail="Activate from the original authoring context.")

        await self.revisions.record(
            workflow_id=draft_id,
            bot_id=bot.id,
            user_id=user.id,
            plan=revision.workflow.model_copy(update={"replaces": draft_id}),
            origin=SubscriptionOrigin.BOT,
            cause=request,
        )

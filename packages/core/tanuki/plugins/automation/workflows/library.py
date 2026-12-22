from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.models.user import User
from tanuki.plugin.registry import PluginRegistry
from tanuki.plugins.automation.workflows import queries
from tanuki.plugins.automation.workflows.capabilities import capabilities
from tanuki.plugins.automation.workflows.models import WorkflowDefinition
from tanuki.plugins.automation.workflows.safeguard import WorkflowSafeguard
from tanuki.plugins.automation.workflows.schema import (
    NotificationListItem,
    RevisionDetail,
    WorkflowAgentOption,
    WorkflowAuthoringDetail,
    WorkflowDetail,
    WorkflowMetadata,
)
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol, IdentityProtocol
from tanuki.queries.connection import list_bot_connections
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.subscription import SubscriptionDetail

PAGE_SIZE = 40


def describe(
    bot_id: UUID, subscription: Subscription | SubscriptionDetail, definition: WorkflowDefinition | None
) -> WorkflowDetail:
    return WorkflowDetail(
        draft=isinstance(subscription, SubscriptionDetail),
        bot_id=bot_id,
        subscription=SubscriptionDetail.model_validate(subscription),
        layout=WorkflowMetadata.model_validate(definition, from_attributes=True) if definition else None,
    )


class WorkflowLibrary:
    def __init__(
        self,
        *,
        db: AsyncSession,
        plugins: PluginRegistry,
        bots: BotRegistryProtocol,
        access: BotAccessProtocol,
        identities: IdentityProtocol,
        safeguard: WorkflowSafeguard,
    ) -> None:
        self.db = db
        self.plugins = plugins
        self.bots = bots
        self.access = access
        self.identities = identities
        self.safeguard = safeguard

    async def editable(self, user: User) -> dict[UUID, Bot]:
        return {bot.id: bot for bot, level in await self._visible(user=user) if level != BotAccessLevel.USE}

    async def authoring(self, bot: Bot, user: User) -> WorkflowAuthoringDetail:
        options = capabilities(registry=self.plugins, admin=self.identities.is_admin(user=user))
        agents = [
            WorkflowAgentOption(id=item.id, name=item.name, access=level)
            for item, level in await self._visible(user=user)
            if level != BotAccessLevel.USE
        ]
        assignments = await list_bot_connections(db=self.db, bot_id=bot.id)
        return WorkflowAuthoringDetail(
            primary_bot_id=bot.id,
            agents=agents,
            connected_plugins=[assignment.plugin for assignment in assignments],
            triggers=options.triggers,
            actions=options.actions,
            destinations=options.destinations,
            runners=options.runners,
            workflow_code=options.workflow_code,
        )

    async def workflows(self, user: User) -> list[WorkflowDetail]:
        editable = await self.editable(user=user)
        drafts = await queries.list_drafts(db=self.db, bot_ids=list(editable))
        live = await queries.list_workflows(
            db=self.db, bot_ids=list(editable), internal_types=self.plugins.internal_types
        )
        details = [
            describe(bot_id=definition.bot_id, subscription=definition.draft, definition=definition)
            for definition in drafts
            if definition.draft
        ] + [
            describe(bot_id=subscription.bot_id, subscription=subscription, definition=definition)
            for subscription, definition in live
        ]
        details = [
            detail
            for detail in details
            if not detail.layout
            or not detail.layout.graph
            or all(agent.bot_id in editable for agent in detail.layout.graph.agents)
        ]
        return await self._with_revisions(user=user, details=details)

    async def families(self, user: User, workflow_ids: list[UUID]) -> dict[UUID, UUID]:
        recorded = await queries.list_workflow_families(
            db=self.db, user_id=user.id, workflow_ids=workflow_ids
        )
        return {identifier: identifier for identifier in workflow_ids} | {
            family_id: workflow_id for workflow_id, family_id in recorded
        }

    async def revisions(self, user: User, workflow_id: UUID) -> list[RevisionDetail]:
        revision = await queries.find_revision(db=self.db, workflow_id=workflow_id)
        if not revision or revision.user_id != user.id:
            return []

        bot = await self.bots.find_bot(bot_id=revision.bot_id)
        if not bot or not await self.access.allows(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT):
            return []

        rows = await queries.list_revisions(
            db=self.db, family_id=revision.family_id, bot_id=bot.id, user_id=user.id
        )
        return [
            RevisionDetail(revision_id=row.id, workflow_id=row.workflow_id, plan=row.workflow) for row in rows
        ]

    async def notifications(self, user: User) -> list[NotificationListItem]:
        rows = await queries.list_notifications(
            db=self.db,
            bot_ids=[str(bot.id) for bot, _ in await self._visible(user=user)],
            user_id=user.id,
            limit=PAGE_SIZE,
        )
        return [
            NotificationListItem(id=identifier, bot_id=bot_id, occurred_at=at, title=title, text=text)
            for identifier, bot_id, at, title, text in rows
            if title is not None
        ]

    async def _visible(self, user: User) -> list[tuple[Bot, BotAccessLevel]]:
        bots = await self.bots.list_bots()
        levels = await self.access.levels(bots=bots, user_id=user.id)
        return [(bot, levels[bot.id]) for bot in bots if bot.id in levels]

    async def _with_revisions(self, user: User, details: list[WorkflowDetail]) -> list[WorkflowDetail]:
        latest = await queries.list_latest_revisions(
            db=self.db, workflow_ids=[detail.subscription.id for detail in details]
        )
        revisions = {revision.workflow_id: revision for revision in latest}
        return [
            detail.model_copy(
                update={
                    "revision_id": revision.id,
                    "maintenance": self.safeguard.maintenance(revision=revision),
                    "maintenance_goal": revision.goal if revision.user_id == user.id else None,
                }
            )
            if (revision := revisions.get(detail.subscription.id))
            else detail
            for detail in details
        ]

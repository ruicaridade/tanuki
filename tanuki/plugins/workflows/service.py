from typing import override
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import SubscriptionNotFoundError, SubscriptionRefusedError
from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink
from tanuki.lib.plugin import WorkflowAction
from tanuki.lib.registry import PluginRegistry
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.models.user import User
from tanuki.plugins.workflows import queries
from tanuki.plugins.workflows import triggers as signals
from tanuki.plugins.workflows.capabilities import capabilities
from tanuki.plugins.workflows.errors import InvalidWorkflowError, WorkflowDestinationError
from tanuki.plugins.workflows.events import (
    DraftDeleted,
    StepReady,
    WorkflowSaved,
)
from tanuki.plugins.workflows.models import WorkflowDefinition
from tanuki.plugins.workflows.proto import WorkflowCodeProtocol, WorkflowProtocol
from tanuki.plugins.workflows.schema import (
    NotificationListItem,
    OutputStep,
    TriggerOption,
    WorkflowAgentOption,
    WorkflowAuthoringDetail,
    WorkflowCreate,
    WorkflowDetail,
    WorkflowGraph,
    WorkflowMetadata,
    WorkflowPlan,
)
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol, IdentityProtocol, SubscriptionManageProtocol
from tanuki.queries.connection import list_bot_connections
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.base import Conversational
from tanuki.schema.events.bot import (
    TurnDelivery,
)
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionDetail,
    SubscriptionFilter,
    SubscriptionOperator,
    SubscriptionOrigin,
)

PAGE_SIZE = 40


def _workflow(subscription: Subscription, definition: WorkflowDefinition | None) -> WorkflowDetail:
    return WorkflowDetail(
        bot_id=subscription.bot_id,
        subscription=SubscriptionDetail.model_validate(subscription),
        layout=WorkflowMetadata.model_validate(definition, from_attributes=True) if definition else None,
    )


class WorkflowService(WorkflowProtocol):
    def __init__(
        self,
        *,
        db: AsyncSession,
        plugins: PluginRegistry,
        code: WorkflowCodeProtocol,
        sink: EventSink,
        bots: BotRegistryProtocol,
        access: BotAccessProtocol,
        identities: IdentityProtocol,
        subscriptions: SubscriptionManageProtocol,
    ) -> None:
        self.db = db
        self.plugins = plugins
        self.code = code
        self.sink = sink
        self.bots = bots
        self.access = access
        self.identities = identities
        self.subscriptions = subscriptions

    async def _visible(self, user: User) -> list[tuple[Bot, BotAccessLevel]]:
        bots = await self.bots.list_bots()
        levels = await self.access.levels(bots=bots, user_id=user.id)
        return [(bot, levels[bot.id]) for bot in bots if bot.id in levels]

    @override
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

    @override
    async def create_for_bot(self, bot: Bot, user: User, plan: WorkflowPlan) -> WorkflowDetail:
        if plan.graph.roots[0].bot_id != bot.id:
            raise InvalidWorkflowError(detail="Use primary_bot_id for the first agent after the trigger.")
        options = capabilities(registry=self.plugins, admin=self.identities.is_admin(user=user))
        trigger = next((item for item in options.triggers if item.event_type == plan.event_type), None)
        if trigger is None:
            raise InvalidWorkflowError(detail="Choose a trigger from workflow_capabilities.")
        if plan.graph.requires_owner and not trigger.external_delivery:
            raise InvalidWorkflowError(detail="This trigger does not support code or plugin delivery.")
        if any(output.delivery == "origin" for output in plan.graph.outputs) and not trigger.reply:
            raise InvalidWorkflowError(detail="This trigger cannot reply where it started.")
        return await self._save(bot=bot, user=user, draft=plan.workflow(), origin=SubscriptionOrigin.BOT)

    @override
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

        draft = WorkflowCreate(
            title=saved.title,
            graph=saved.graph,
            replaces=draft_id,
            subscription=SubscriptionCreate(
                event_type=saved.draft.event_type,
                filter=saved.draft.filter,
                instruction=saved.draft.instruction,
                delivery=saved.draft.delivery,
                expires_at=saved.draft.expires_at,
            ),
        )
        return await self.save(bot=bot, user=user, draft=draft)

    @override
    async def workflows(self, user: User) -> list[WorkflowDetail]:
        identifiers = [bot.id for bot, level in await self._visible(user=user) if level != BotAccessLevel.USE]
        rows = await queries.list_workflows(db=self.db, bot_ids=identifiers)
        drafts = await queries.list_drafts(db=self.db, bot_ids=identifiers)
        return [
            WorkflowDetail(
                draft=True,
                bot_id=item.bot_id,
                subscription=item.draft,
                layout=WorkflowMetadata.model_validate(item, from_attributes=True),
            )
            for item in drafts
            if item.draft and item.graph and all(step.bot_id in identifiers for step in item.graph.agents)
        ] + [
            _workflow(subscription=subscription, definition=definition)
            for subscription, definition in rows
            if not definition
            or not definition.graph
            or all(agent.bot_id in identifiers for agent in definition.graph.agents)
        ]

    async def _agents(
        self, bot: Bot, user: User, draft: WorkflowCreate, graph: WorkflowGraph, signal: TriggerOption | None
    ) -> dict[UUID, Bot]:
        primary = graph.roots[0]
        requested = draft.subscription
        scheduled = self.plugins.owner(event_type=requested.event_type) == "schedules"
        replies = [step for step in graph.outputs if step.delivery == "origin"]
        if (
            primary.bot_id != bot.id
            or primary.instruction != requested.instruction
            or draft.destination is not None
            or bool(replies) != (requested.delivery == TurnDelivery.ORIGIN)
            or len(replies) > 1
            or any(step.inputs != (primary.id,) for step in replies)
            or (
                not signal
                and not scheduled
                and (len(graph.roots) > 1 or any(step.delivery == "notification" for step in graph.outputs))
            )
        ):
            raise InvalidWorkflowError()

        allowed = {
            item.id: item for item, level in await self._visible(user=user) if level != BotAccessLevel.USE
        }
        if any(step.bot_id not in allowed for step in graph.agents):
            raise InvalidWorkflowError()
        if signal and not signals.valid(option=signal, draft=requested, bots=set(allowed)):
            raise InvalidWorkflowError()
        observer = self.plugins.observer(event_type=requested.event_type)
        if (
            replies
            and graph.children(step_id=replies[0].id)
            and (not observer or observer.reply_receipt is None)
        ):
            raise InvalidWorkflowError()
        if graph.code_steps and (
            not self.identities.is_admin(user=user)
            or any(not self.code.supports(step=step) for step in graph.code_steps)
        ):
            raise InvalidWorkflowError()
        if graph.requires_owner:
            if signal or not observer or not observer.supports_external_delivery:
                raise InvalidWorkflowError()
            if not draft.draft:
                for identifier in {step.bot_id for step in graph.agents}:
                    await self.access.require(
                        bot=allowed[identifier], user_id=user.id, level=BotAccessLevel.OWNER
                    )
        await self._validate_outputs(bot=bot, draft=draft, graph=graph)
        return allowed

    async def _validate_outputs(self, bot: Bot, draft: WorkflowCreate, graph: WorkflowGraph) -> None:
        for position, output in enumerate(graph.steps, start=1):
            if not isinstance(output, OutputStep) or output.delivery != "plugin":
                continue
            plugin = self.plugins.plugins.get(output.plugin)
            if not isinstance(plugin, WorkflowAction) or (
                graph.children(step_id=output.id) and plugin.delivery_receipt is None
            ):
                raise WorkflowDestinationError(position=position)
            if not draft.draft and not await plugin.accepts_target(
                events=self.sink, bot=bot, target=output.target, title=output.title or draft.title
            ):
                raise WorkflowDestinationError(position=position, bot=bot.name)

    async def _register_steps(
        self, graph: WorkflowGraph, subscription: Subscription, agents: dict[UUID, Bot], signal: bool
    ) -> None:
        for step in graph.agents:
            if not signal and step == graph.roots[0]:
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

    @override
    async def discard(self, bot: Bot, user: User, draft_id: UUID) -> None:
        item = await queries.find_definition(db=self.db, subscription_id=draft_id, lock=True)
        allowed = {entry.id for entry, level in await self._visible(user=user) if level != BotAccessLevel.USE}
        if (
            not item
            or not item.draft
            or item.bot_id != bot.id
            or not item.graph
            or any(step.bot_id not in allowed for step in item.graph.agents)
        ):
            raise SubscriptionNotFoundError(subscription_id=draft_id)
        await queries.delete_definition(db=self.db, subscription_id=draft_id)
        await self.sink.emit(event=DraftDeleted(bot_id=bot.id, draft_id=draft_id, user_id=user.id))

    async def _replace_draft(
        self, draft: WorkflowCreate, agents: dict[UUID, Bot]
    ) -> SubscriptionOrigin | None:
        graph = draft.graph

        if draft.replaces:
            existing = await queries.find_definition(db=self.db, subscription_id=draft.replaces, lock=True)
            if existing and existing.draft:
                if (
                    not graph
                    or not existing.graph
                    or any(step.bot_id not in agents for step in existing.graph.agents)
                ):
                    raise InvalidWorkflowError()
                await queries.delete_definition(db=self.db, subscription_id=draft.replaces)
                return existing.draft.origin

        return None

    async def _replace_subscription(
        self, draft: WorkflowCreate, agents: dict[UUID, Bot], bot: Bot, user: User
    ) -> tuple[Subscription | None, SubscriptionOrigin]:
        requested = draft.subscription
        graph = draft.graph
        if draft.replaces:
            previous = await queries.find_subscription_for_update(db=self.db, subscription_id=draft.replaces)
            if (
                previous is None
                or previous.event_type == StepReady.type
                or (previous.bot_id != bot.id and previous.bot_id not in agents)
            ):
                raise SubscriptionNotFoundError(subscription_id=draft.replaces)
            if previous.origin == SubscriptionOrigin.SYSTEM:
                raise SubscriptionRefusedError(reason="System rules are read-only.")

            definition = await queries.find_definition(db=self.db, subscription_id=previous.id)
            prior = definition.graph if definition else None
            if prior and (not graph or any(step.bot_id not in agents for step in prior.agents)):
                raise InvalidWorkflowError()
            unchanged = (prior is None and graph is None) or (
                prior is not None and graph is not None and prior.same_plan(other=graph)
            )
            if (
                unchanged
                and previous.bot_id == bot.id
                and previous.event_type == requested.event_type
                and previous.filter == requested.filter
                and previous.instruction == requested.instruction
                and previous.delivery == requested.delivery
                and previous.expires_at == requested.expires_at
            ):
                await queries.delete_definition(db=self.db, subscription_id=previous.id)
                return previous, previous.origin
            await self.subscriptions.unsubscribe(
                bot=agents.get(previous.bot_id, bot),
                subscription_id=previous.id,
                deleted_by=user.actor_id,
                deleted_by_user_id=user.id,
            )

            return None, previous.origin

        return None, SubscriptionOrigin.USER

    @override
    async def save(self, bot: Bot, user: User, draft: WorkflowCreate) -> WorkflowDetail:
        return await self._save(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.USER)

    async def _save(
        self, bot: Bot, user: User, draft: WorkflowCreate, origin: SubscriptionOrigin
    ) -> WorkflowDetail:
        requested = draft.subscription
        if (
            requested.instruction is None
            or (
                draft.destination is not None
                and (
                    requested.delivery == TurnDelivery.ORIGIN
                    or self.plugins.owner(event_type=requested.event_type) != "schedules"
                )
            )
            or (requested.expires_at is not None and requested.expires_at.tzinfo is None)
        ):
            raise InvalidWorkflowError()

        graph = draft.graph
        if graph is None:
            await self.access.require(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT)

        kind = self.plugins.events.types.get(requested.event_type)
        signal = None
        if kind and not issubclass(kind, Conversational):
            signal = signals.option(
                registry=self.plugins, kind=kind, admin=self.identities.is_admin(user=user)
            )
            if not signal or not graph:
                raise InvalidWorkflowError()
        agents = (
            await self._agents(bot=bot, user=user, draft=draft, graph=graph, signal=signal) if graph else {}
        )
        if draft.draft and (not graph or not kind or requested.event_type == StepReady.type):
            raise InvalidWorkflowError()

        draft_origin = await self._replace_draft(draft=draft, agents=agents)
        origin = draft_origin or origin
        if draft.draft:
            if draft.replaces and draft_origin is None:
                raise InvalidWorkflowError()
            planned = SubscriptionDetail(
                id=draft.replaces or uuid7(),
                origin=origin,
                created_by=user.actor_id,
                created_at=utc_now(),
                **requested.model_dump(),
            )
            await queries.create_definition(db=self.db, bot_id=bot.id, subscription=planned, definition=draft)
            await self.sink.emit(
                event=WorkflowSaved(bot_id=bot.id, subscription_id=planned.id, user_id=user.id, draft=True)
            )
            return WorkflowDetail(draft=True, bot_id=bot.id, subscription=planned, layout=draft)

        subscription = None
        if draft.replaces and draft_origin is None:
            subscription, origin = await self._replace_subscription(
                draft=draft, agents=agents, bot=bot, user=user
            )

        if subscription is None:
            create = (
                self.subscriptions.create_managed_subscription if signal else self.subscriptions.subscribe
            )
            subscription = await create(
                bot=bot, draft=requested, created_by=user.actor_id, created_by_user_id=user.id, origin=origin
            )

            if graph:
                await self._register_steps(
                    graph=graph, subscription=subscription, agents=agents, signal=signal is not None
                )

        await queries.create_definition(
            db=self.db, bot_id=bot.id, subscription=subscription, definition=draft
        )
        await self.sink.emit(
            event=WorkflowSaved(bot_id=bot.id, subscription_id=subscription.id, user_id=user.id)
        )
        return WorkflowDetail(
            bot_id=bot.id, subscription=SubscriptionDetail.model_validate(subscription), layout=draft
        )

    @override
    async def notifications(self, user: User) -> list[NotificationListItem]:
        identifiers = [str(bot.id) for bot, _ in await self._visible(user=user)]
        rows = await queries.list_notifications(
            db=self.db,
            bot_ids=identifiers,
            user_id=user.id,
            limit=PAGE_SIZE,
        )
        return [
            NotificationListItem(id=identifier, bot_id=bot_id, occurred_at=at, title=title, text=text)
            for identifier, bot_id, at, title, text in rows
            if title is not None
        ]

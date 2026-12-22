from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import SubscriptionNotFoundError, SubscriptionRefusedError
from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.models.user import User
from tanuki.plugin.registry import PluginRegistry
from tanuki.plugin.replies import ReplyChannel
from tanuki.plugin.workflow import WorkflowAction
from tanuki.plugins.automation.workflows import queries, revisions, routing
from tanuki.plugins.automation.workflows import triggers as signals
from tanuki.plugins.automation.workflows.capabilities import capabilities
from tanuki.plugins.automation.workflows.code import SandboxExecutor
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError, WorkflowDestinationError
from tanuki.plugins.automation.workflows.events import (
    DraftDeleted,
    StepReady,
    WorkflowSaved,
    WorkflowStateUpdated,
)
from tanuki.plugins.automation.workflows.models import WorkflowDefinition, WorkflowRevision
from tanuki.plugins.automation.workflows.schema import (
    Automation,
    Maintenance,
    NotificationListItem,
    OutputStep,
    RevisionDetail,
    SimulationCreate,
    SimulationDetail,
    StateDetail,
    StateUpdate,
    TriggerOption,
    WorkflowAgentOption,
    WorkflowAuthoringDetail,
    WorkflowCreate,
    WorkflowDetail,
    WorkflowGraph,
    WorkflowMetadata,
    WorkflowPlan,
    WorkflowSave,
)
from tanuki.plugins.automation.workflows.simulation import simulate
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol, IdentityProtocol, SubscriptionManageProtocol
from tanuki.queries.connection import list_bot_connections
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.base import Conversational
from tanuki.schema.events.bot import (
    BotTurnRequested,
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
from tanuki.schema.workflow import TimedTrigger, WorkflowResult

PAGE_SIZE = 40
MAX_EXAMPLES = 8


def _workflow(subscription: Subscription, definition: WorkflowDefinition | None) -> WorkflowDetail:
    return WorkflowDetail(
        bot_id=subscription.bot_id,
        subscription=SubscriptionDetail.model_validate(subscription),
        layout=WorkflowMetadata.model_validate(definition, from_attributes=True) if definition else None,
    )


def _check_decisions(
    graph: WorkflowGraph, signal: TriggerOption | None, bot_id: UUID, bot_authored: bool
) -> None:
    if sum(len(step.examples) for step in graph.decisions) > MAX_EXAMPLES:
        raise InvalidWorkflowError(detail="Use up to eight decision examples in total.")
    for step in graph.agents:
        conditions = [
            child.input_conditions[step.id]
            for child in graph.children(step_id=step.id)
            if step.id in child.input_conditions
        ]
        if not step.examples:
            if bot_authored and signal and step in graph.roots and conditions:
                raise InvalidWorkflowError(detail="Include input and expected examples for both branches.")
            continue
        if step.bot_id != bot_id or (not signal and step in graph.roots):
            raise InvalidWorkflowError(detail="Use event or downstream decisions by the primary bot.")
        if len({case.input for case in step.examples}) != len(step.examples):
            raise InvalidWorkflowError(detail="Each decision example needs a distinct input.")
        for condition in conditions:
            paths = {
                routing.matches(
                    graph=graph,
                    source=step.id,
                    condition=condition,
                    result=WorkflowResult(text=case.expected),
                )
                for case in step.examples
            }
            if paths != {True, False}:
                raise InvalidWorkflowError(detail="Exercise both sides of each decision condition.")


def _preview(graph: WorkflowGraph) -> SimulationDetail:
    preview = simulate(request=SimulationCreate(graph=graph))
    if preview.errors:
        raise InvalidWorkflowError(detail=" ".join(preview.errors))

    return preview


class WorkflowService:
    def __init__(
        self,
        *,
        db: AsyncSession,
        plugins: PluginRegistry,
        code: SandboxExecutor,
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

    async def state(
        self, workflow_id: UUID, bot_id: UUID, name: str, change: StateUpdate | None = None
    ) -> StateDetail:
        if change is not None:
            if not await queries.find_subscription_for_update(db=self.db, subscription_id=workflow_id):
                raise InvalidWorkflowError(detail="This workflow is no longer active.")
            revision = await queries.update_state(
                db=self.db, workflow_id=workflow_id, bot_id=bot_id, change=change
            )
            if revision is not None:
                await self.sink.emit(
                    event=WorkflowStateUpdated(
                        workflow_id=workflow_id, bot_id=bot_id, name=change.name, revision=revision
                    )
                )
                return StateDetail(name=change.name, value=change.value, revision=revision)

        current = await queries.find_state(db=self.db, workflow_id=workflow_id, bot_id=bot_id, name=name)
        return StateDetail(
            name=name,
            value=current.value if current else None,
            revision=current.revision if current else 0,
            conflict=change is not None,
        )

    async def _visible(self, user: User) -> list[tuple[Bot, BotAccessLevel]]:
        bots = await self.bots.list_bots()
        levels = await self.access.levels(bots=bots, user_id=user.id)
        return [(bot, levels[bot.id]) for bot in bots if bot.id in levels]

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

    async def create_for_bot(self, bot: Bot, user: User, plan: WorkflowPlan) -> WorkflowDetail:
        if not plan.graph.direct and plan.graph.roots[0].bot_id != bot.id:
            raise InvalidWorkflowError(detail="Use primary_bot_id for the first agent after the trigger.")
        options = capabilities(registry=self.plugins, admin=self.identities.is_admin(user=user))
        trigger = next((item for item in options.triggers if item.event_type == plan.event_type), None)
        if trigger is None:
            raise InvalidWorkflowError(detail="Choose a trigger from workflow_capabilities.")
        if plan.graph.requires_owner and not trigger.external_delivery:
            raise InvalidWorkflowError(detail="This trigger does not support code or plugin delivery.")
        if any(output.delivery == "origin" for output in plan.graph.outputs) and not trigger.reply:
            raise InvalidWorkflowError(detail="This trigger cannot reply where it started.")
        draft = plan.workflow()
        if plan.activate and self._needs_verification(graph=plan.graph):
            saved = await self._save(
                bot=bot,
                user=user,
                draft=draft.model_copy(update={"draft": True}),
                origin=SubscriptionOrigin.BOT,
            )
            return await self._verify(detail=saved)
        return await self._save(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.BOT)

    async def _verify(self, detail: WorkflowDetail) -> WorkflowDetail:
        workflow_id = detail.subscription.id
        revision = await queries.find_revision(db=self.db, workflow_id=workflow_id)

        if self.plugins.maintainer is None:
            raise InvalidWorkflowError(detail="Enable maintenance to verify this workflow.")
        if revision is None:
            raise InvalidWorkflowError(detail="Review and save this legacy draft before activating it.")

        await self.plugins.maintainer.verify(events=self.sink, workflow_id=workflow_id)

        return detail.model_copy(
            update={
                "verification_pending": True,
                "revision_id": revision.id,
                "maintenance": self._maintenance(revision=revision),
            }
        )

    def _needs_verification(self, graph: WorkflowGraph) -> bool:
        return self.plugins.maintainer is not None and (
            bool(graph.decisions) or isinstance(self.sink.cause, BotTurnRequested)
        )

    def _maintenance(self, revision: WorkflowRevision) -> Maintenance:
        return "automatic" if revision.delegated and self.plugins.maintainer is not None else "manual"

    async def _forget(self, workflow_id: UUID) -> None:
        if self.plugins.maintainer is not None:
            await self.plugins.maintainer.forget(events=self.sink, workflow_id=workflow_id)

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

        if isinstance(self.sink.cause, BotTurnRequested):
            revision = await queries.find_revision(db=self.db, workflow_id=draft_id)
            if (
                not revision
                or not revision.delegated
                or revision.visibility != self.sink.cause.memory_actor_id
            ):
                raise InvalidWorkflowError(detail="Activate from the original authoring context.")
            await revisions.record(
                db=self.db,
                sink=self.sink,
                workflow_id=draft_id,
                bot_id=bot.id,
                user_id=user.id,
                plan=WorkflowCreate.model_validate_json(revision.plan).model_copy(
                    update={"replaces": draft_id}
                ),
                origin=SubscriptionOrigin.BOT,
                cause=self.sink.cause,
            )
        if self._needs_verification(graph=saved.graph):
            return await self._verify(
                detail=WorkflowDetail(
                    draft=True,
                    bot_id=bot.id,
                    subscription=saved.draft,
                    layout=WorkflowMetadata.model_validate(saved, from_attributes=True),
                ),
            )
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
        return await self._save(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.BOT)

    async def workflows(self, user: User) -> list[WorkflowDetail]:
        identifiers = [bot.id for bot, level in await self._visible(user=user) if level != BotAccessLevel.USE]
        rows = await queries.list_workflows(
            db=self.db, bot_ids=identifiers, internal_types=self.plugins.internal_types
        )
        drafts = await queries.list_drafts(db=self.db, bot_ids=identifiers)
        details = [
            WorkflowDetail(
                draft=True,
                bot_id=item.bot_id,
                subscription=item.draft,
                layout=WorkflowMetadata.model_validate(item, from_attributes=True),
            )
            for item in drafts
            if item.draft
            and (not item.graph or all(step.bot_id in identifiers for step in item.graph.agents))
        ] + [
            _workflow(subscription=subscription, definition=definition)
            for subscription, definition in rows
            if not definition
            or not definition.graph
            or all(agent.bot_id in identifiers for agent in definition.graph.agents)
        ]

        latest = await queries.list_latest_revisions(
            db=self.db, workflow_ids=[detail.subscription.id for detail in details]
        )
        by_id = {row.workflow_id: row for row in latest}
        for index, detail in enumerate(details):
            revision = by_id.get(detail.subscription.id)
            if revision:
                details[index] = detail.model_copy(
                    update={
                        "revision_id": revision.id,
                        "maintenance": self._maintenance(revision=revision),
                        "maintenance_goal": "\n".join(revision.requests)
                        if revision.user_id == user.id
                        else None,
                    }
                )
        return details

    def _is_timer(self, event_type: str) -> bool:
        kind = self.plugins.events.types.get(event_type)
        return kind is not None and issubclass(kind, TimedTrigger)

    def _signal(self, user: User, draft: WorkflowCreate) -> TriggerOption | None:
        kind = self.plugins.events.types.get(draft.subscription.event_type)

        if kind is None or issubclass(kind, Conversational):
            return None

        signal = signals.option(registry=self.plugins, kind=kind, admin=self.identities.is_admin(user=user))
        if signal is None or draft.graph is None:
            raise InvalidWorkflowError()

        return signal

    async def _agents(
        self,
        *,
        bot: Bot,
        user: User,
        draft: WorkflowCreate,
        graph: WorkflowGraph,
        signal: TriggerOption | None,
        bot_authored: bool,
    ) -> dict[UUID, Bot]:
        _check_decisions(graph=graph, signal=signal, bot_id=bot.id, bot_authored=bot_authored)
        primary = None if graph.direct else graph.roots[0]
        requested = draft.subscription
        scheduled = self._is_timer(event_type=requested.event_type)
        replies = [step for step in graph.outputs if step.delivery == "origin"]
        if (
            (
                primary is None
                and (
                    not (scheduled or signal)
                    or requested.instruction is not None
                    or requested.delivery != TurnDelivery.NONE
                )
            )
            or (
                primary is not None
                and (primary.bot_id != bot.id or primary.instruction != requested.instruction)
            )
            or draft.destination is not None
            or bool(replies) != (requested.delivery == TurnDelivery.ORIGIN)
            or len(replies) > 1
            or any(primary is None or step.inputs != (primary.id,) for step in replies)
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
        if bot.id not in allowed or any(step.bot_id not in allowed for step in graph.agents):
            raise InvalidWorkflowError()
        if signal and not signals.valid(option=signal, draft=requested, bots=set(allowed)):
            raise InvalidWorkflowError()
        observer = self.plugins.observer(event_type=requested.event_type)
        if observer and ((scheduled and draft.draft) or (signal and signal.requires_connection)):
            refusal = await observer.can_observe(db=self.db, bot=bot, draft=requested)
            if refusal is not None:
                raise InvalidWorkflowError(detail=refusal)
        if (
            replies
            and graph.children(step_id=replies[0].id)
            and (not isinstance(observer, ReplyChannel) or observer.reply_receipt is None)
        ):
            raise InvalidWorkflowError()
        if graph.code_steps and (
            not self.identities.is_admin(user=user)
            or any(not self.code.supports(step=step) for step in graph.code_steps)
        ):
            raise InvalidWorkflowError()
        if graph.requires_owner:
            if (
                (signal and not signal.external_delivery)
                or not observer
                or not observer.supports_external_delivery
            ):
                raise InvalidWorkflowError()
            if not draft.draft:
                for identifier in {bot.id, *(step.bot_id for step in graph.agents)}:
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

    async def discard(self, bot: Bot, user: User, draft_id: UUID) -> None:
        item = await queries.find_definition(db=self.db, subscription_id=draft_id, lock=True)
        allowed = {entry.id for entry, level in await self._visible(user=user) if level != BotAccessLevel.USE}
        if (
            not item
            or not item.draft
            or item.bot_id != bot.id
            or (item.graph is not None and any(step.bot_id not in allowed for step in item.graph.agents))
        ):
            raise SubscriptionNotFoundError(subscription_id=draft_id)
        await self._forget(workflow_id=draft_id)
        await queries.delete_definition(db=self.db, subscription_id=draft_id)
        await self.sink.emit(event=DraftDeleted(bot_id=bot.id, draft_id=draft_id, user_id=user.id))

    async def _replace_draft(
        self, draft: WorkflowCreate, agents: dict[UUID, Bot]
    ) -> SubscriptionOrigin | None:
        graph = draft.graph

        if draft.replaces:
            existing = await queries.find_definition(db=self.db, subscription_id=draft.replaces, lock=True)
            if existing and existing.draft:
                if not existing.graph and not graph and existing.bot_id in agents:
                    await self._forget(workflow_id=draft.replaces)
                    await queries.delete_definition(db=self.db, subscription_id=draft.replaces)
                    return existing.draft.origin
                if (
                    not graph
                    or not existing.graph
                    or existing.bot_id not in agents
                    or any(step.bot_id not in agents for step in existing.graph.agents)
                ):
                    raise InvalidWorkflowError()
                await self._forget(workflow_id=draft.replaces)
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
                and previous.created_by_user_id == user.id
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

    async def apply_revision(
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
        draft = plan.replace(plan=WorkflowCreate.model_validate_json(previous.plan), workflow_id=workflow_id)
        saved = await self._save(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.BOT)
        if workflow_id != saved.subscription.id:
            await queries.update_revision_state(
                db=self.db, previous=workflow_id, replacement=saved.subscription.id
            )
        return saved

    async def save(self, bot: Bot, user: User, draft: WorkflowSave) -> WorkflowDetail:
        if draft.maintenance == "automatic" and self.plugins.maintainer is None:
            raise InvalidWorkflowError(detail="Enable maintenance before turning on automatic maintenance.")

        saved = await self._save(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.USER)
        if draft.replaces:
            await self._forget(workflow_id=draft.replaces)
        if saved.maintenance == "automatic":
            saved = saved.model_copy(update={"maintenance_goal": (draft.maintenance_goal or "").strip()})
            if not saved.draft:
                return await self._verify(detail=saved)
        return saved

    def _check_request(self, draft: WorkflowCreate) -> None:
        requested = draft.subscription
        graph = draft.graph

        if requested.instruction is None and (graph is None or not graph.direct):
            raise InvalidWorkflowError()

        if draft.destination is not None and (
            requested.delivery == TurnDelivery.ORIGIN or not self._is_timer(event_type=requested.event_type)
        ):
            raise InvalidWorkflowError()

        if requested.expires_at is not None and requested.expires_at.tzinfo is None:
            raise InvalidWorkflowError()

        if draft.draft and (
            graph is None
            or requested.event_type not in self.plugins.events.types
            or requested.event_type == StepReady.type
        ):
            raise InvalidWorkflowError()

    async def _save(
        self, bot: Bot, user: User, draft: WorkflowCreate, origin: SubscriptionOrigin
    ) -> WorkflowDetail:
        self._check_request(draft=draft)
        preview = _preview(graph=draft.graph) if draft.graph and origin == SubscriptionOrigin.BOT else None

        if draft.graph is None:
            await self.access.require(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT)

        signal = self._signal(user=user, draft=draft)
        agents = {bot.id: bot}
        if draft.graph is not None:
            agents = await self._agents(
                bot=bot,
                user=user,
                draft=draft,
                graph=draft.graph,
                signal=signal,
                bot_authored=origin == SubscriptionOrigin.BOT,
            )

        replaced = await self._replace_draft(draft=draft, agents=agents)
        subscription: Subscription | SubscriptionDetail
        if draft.draft:
            subscription = self._plan(user=user, draft=draft, origin=origin, replaced=replaced)
        else:
            subscription = await self._activate(
                bot=bot,
                user=user,
                draft=draft,
                origin=origin,
                replaced=replaced,
                agents=agents,
                signal=signal,
            )

        return await self._record(
            bot=bot, user=user, draft=draft, origin=origin, subscription=subscription, preview=preview
        )

    def _plan(
        self,
        user: User,
        draft: WorkflowCreate,
        origin: SubscriptionOrigin,
        replaced: SubscriptionOrigin | None,
    ) -> SubscriptionDetail:
        if draft.replaces and replaced is None:
            raise InvalidWorkflowError()

        return SubscriptionDetail(
            id=draft.replaces or uuid7(),
            origin=replaced or origin,
            created_by=user.actor_id,
            created_at=utc_now(),
            **draft.subscription.model_dump(),
        )

    async def _activate(
        self,
        *,
        bot: Bot,
        user: User,
        draft: WorkflowCreate,
        origin: SubscriptionOrigin,
        replaced: SubscriptionOrigin | None,
        agents: dict[UUID, Bot],
        signal: TriggerOption | None,
    ) -> Subscription:
        origin = replaced or origin

        if draft.replaces and replaced is None:
            unchanged, origin = await self._replace_subscription(
                draft=draft, agents=agents, bot=bot, user=user
            )
            if unchanged is not None:
                return unchanged

        create = self.subscriptions.create_managed_subscription if signal else self.subscriptions.subscribe
        subscription = await create(
            bot=bot,
            draft=draft.subscription,
            created_by=user.actor_id,
            created_by_user_id=user.id,
            origin=origin,
        )

        if draft.graph is not None:
            await self._register_steps(
                graph=draft.graph, subscription=subscription, agents=agents, signal=signal is not None
            )

        return subscription

    async def _record(
        self,
        *,
        bot: Bot,
        user: User,
        draft: WorkflowCreate,
        origin: SubscriptionOrigin,
        subscription: Subscription | SubscriptionDetail,
        preview: SimulationDetail | None,
    ) -> WorkflowDetail:
        await queries.create_definition(
            db=self.db, bot_id=bot.id, subscription=subscription, definition=draft
        )
        revision = await revisions.record(
            db=self.db,
            sink=self.sink,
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
            maintenance=self._maintenance(revision=revision),
            draft=draft.draft,
            bot_id=bot.id,
            subscription=SubscriptionDetail.model_validate(subscription),
            layout=draft,
            simulation=preview,
        )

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
            RevisionDetail(
                revision_id=row.id,
                workflow_id=row.workflow_id,
                plan=WorkflowCreate.model_validate_json(row.plan),
            )
            for row in rows
        ]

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

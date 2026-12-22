from datetime import timedelta
from typing import override
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import SubscriptionNotFoundError, SubscriptionRefusedError
from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.lib.plugin import ReplyChannel, WorkflowAction
from tanuki.lib.registry import PluginRegistry
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.models.user import User
from tanuki.plugins.automation.workflows import queries, revisions, routing
from tanuki.plugins.automation.workflows import triggers as signals
from tanuki.plugins.automation.workflows.capabilities import capabilities
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError, WorkflowDestinationError
from tanuki.plugins.automation.workflows.events import (
    ApprovalRequired,
    DraftDeleted,
    FailureDetected,
    Incident,
    OutageUpdated,
    RecoveryEvent,
    RepairApplied,
    RepairApproved,
    RepairExhausted,
    RepairVerified,
    StepReady,
    VerificationInconclusive,
    VerificationRequested,
    WorkflowSaved,
    WorkflowStateUpdated,
)
from tanuki.plugins.automation.workflows.models import WorkflowDefinition
from tanuki.plugins.automation.workflows.proto import WorkflowCodeProtocol, WorkflowProtocol
from tanuki.plugins.automation.workflows.schema import (
    Automation,
    NotificationListItem,
    OutputStep,
    RecoveryDetail,
    RecoveryEntry,
    RepairHistory,
    RepairRecord,
    RevisionDetail,
    SimulationCreate,
    StateDetail,
    StateUpdate,
    TriggerOption,
    WorkflowAgentOption,
    WorkflowAuthoringDetail,
    WorkflowCreate,
    WorkflowDetail,
    WorkflowGraph,
    WorkflowHealthListItem,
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
from tanuki.schema.workflow import WorkflowResult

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

    @override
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
        if plan.activate and (plan.graph.decisions or isinstance(self.sink.cause, BotTurnRequested)):
            saved = await self._save(
                bot=bot,
                user=user,
                draft=draft.model_copy(update={"draft": True}),
                origin=SubscriptionOrigin.BOT,
            )
            return await self._stage(bot=bot, user=user, detail=saved)
        return await self._save(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.BOT)

    async def _stage(self, bot: Bot, user: User, detail: WorkflowDetail) -> WorkflowDetail:
        layout = detail.layout
        if not layout:
            raise InvalidWorkflowError()
        identifier = detail.subscription.id
        if await queries.find_recovery(db=self.db, workflow_id=identifier):
            raise InvalidWorkflowError(detail="Verification already requested for this revision.")
        request = self.sink.cause
        revision = await queries.find_revision(db=self.db, workflow_id=identifier)
        if not revision:
            raise InvalidWorkflowError(detail="Review and save this legacy draft before activating it.")
        base = Automation.from_plan(plan=WorkflowCreate.model_validate_json(revision.plan))
        event = VerificationRequested(
            authoring_conversation=request.conversation_key
            if isinstance(request, BotTurnRequested)
            else None,
            correlation_id=uuid7(),
            incident=Incident(
                workflow_id=identifier,
                bot_id=bot.id,
                user_id=user.id,
                title=layout.title,
                occurrence="activation" if detail.draft else f"maintenance:{revision.id}",
                draft=detail.draft,
                failure="Pre-activation decision verification failed."
                if detail.draft
                else "Maintenance check failed.",
                original=layout.graph,
                candidate=layout.graph,
                intent="\n".join(revision.requests),
                revision_id=revision.id,
                family_id=revision.family_id,
                base=base,
                plan=base,
                initial=True,
            ),
        )
        await queries.update_recovery(db=self.db, workflow_id=identifier, event_id=event.id)
        await self.sink.emit(event=event)
        return detail.model_copy(
            update={
                "verification_pending": True,
                "revision_id": revision.id,
                "maintenance": "automatic" if revision.delegated else "manual",
            }
        )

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
        if saved.graph.decisions or isinstance(self.sink.cause, BotTurnRequested):
            return await self._stage(
                bot=bot,
                user=user,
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

    @override
    async def workflows(self, user: User) -> list[WorkflowDetail]:
        identifiers = [bot.id for bot, level in await self._visible(user=user) if level != BotAccessLevel.USE]
        rows = await queries.list_workflows(db=self.db, bot_ids=identifiers)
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
                        "maintenance": "automatic" if revision.delegated else "manual",
                        "maintenance_goal": "\n".join(revision.requests)
                        if revision.user_id == user.id
                        else None,
                    }
                )
        return details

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
        scheduled = self.plugins.owner(event_type=requested.event_type) == "schedules"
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

    @override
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
        await queries.delete_recovery(db=self.db, workflow_id=draft_id)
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
                    await queries.delete_recovery(db=self.db, workflow_id=draft.replaces)
                    await queries.delete_definition(db=self.db, subscription_id=draft.replaces)
                    return existing.draft.origin
                if (
                    not graph
                    or not existing.graph
                    or existing.bot_id not in agents
                    or any(step.bot_id not in agents for step in existing.graph.agents)
                ):
                    raise InvalidWorkflowError()
                await queries.delete_recovery(db=self.db, workflow_id=draft.replaces)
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

    @override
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

    @override
    async def save(self, bot: Bot, user: User, draft: WorkflowSave) -> WorkflowDetail:
        saved = await self._save(bot=bot, user=user, draft=draft, origin=SubscriptionOrigin.USER)
        if draft.replaces:
            await queries.delete_recovery(db=self.db, workflow_id=draft.replaces)
        if saved.maintenance == "automatic":
            saved = saved.model_copy(update={"maintenance_goal": (draft.maintenance_goal or "").strip()})
            if not saved.draft:
                return await self._stage(bot=bot, user=user, detail=saved)
        return saved

    async def _save(
        self, bot: Bot, user: User, draft: WorkflowCreate, origin: SubscriptionOrigin
    ) -> WorkflowDetail:
        requested = draft.subscription
        if (
            (requested.instruction is None and (not draft.graph or not draft.graph.direct))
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
        preview = None
        if graph and origin == SubscriptionOrigin.BOT:
            preview = simulate(request=SimulationCreate(graph=graph))
            if preview.errors:
                raise InvalidWorkflowError(detail=" ".join(preview.errors))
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
            await self._agents(
                bot=bot,
                user=user,
                draft=draft,
                graph=graph,
                signal=signal,
                bot_authored=origin == SubscriptionOrigin.BOT,
            )
            if graph
            else {bot.id: bot}
        )
        if draft.draft and (not graph or not kind or requested.event_type == StepReady.type):
            raise InvalidWorkflowError()

        authored = origin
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
            revision = await revisions.record(
                db=self.db,
                sink=self.sink,
                workflow_id=planned.id,
                bot_id=bot.id,
                user_id=user.id,
                plan=draft,
                origin=authored,
                cause=self.sink.cause,
            )
            await self.sink.emit(
                event=WorkflowSaved(bot_id=bot.id, subscription_id=planned.id, user_id=user.id, draft=True)
            )
            return WorkflowDetail(
                revision_id=revision.id,
                maintenance="automatic" if revision.delegated else "manual",
                draft=True,
                bot_id=bot.id,
                subscription=planned,
                layout=draft,
                simulation=preview,
            )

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
        revision = await revisions.record(
            db=self.db,
            sink=self.sink,
            workflow_id=subscription.id,
            bot_id=bot.id,
            user_id=user.id,
            plan=draft,
            origin=authored,
            cause=self.sink.cause,
        )
        await self.sink.emit(
            event=WorkflowSaved(bot_id=bot.id, subscription_id=subscription.id, user_id=user.id)
        )
        return WorkflowDetail(
            revision_id=revision.id,
            maintenance="automatic" if revision.delegated else "manual",
            bot_id=bot.id,
            subscription=SubscriptionDetail.model_validate(subscription),
            layout=draft,
            simulation=preview,
        )

    @override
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

    @override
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

    @override
    async def approve(self, user: User, workflow_id: UUID, approval_id: UUID) -> None:
        await queries.find_subscription_for_update(db=self.db, subscription_id=workflow_id)
        await queries.find_definition(db=self.db, subscription_id=workflow_id, lock=True)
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

    @override
    async def recovery(self, user: User, workflow_id: UUID) -> RecoveryDetail | None:
        identifier = await queries.find_recovery(db=self.db, workflow_id=workflow_id)
        revision = await queries.find_revision(db=self.db, workflow_id=workflow_id)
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

    @override
    async def health(self, user: User, days: int) -> list[WorkflowHealthListItem]:
        workflows = await self.workflows(user=user)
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

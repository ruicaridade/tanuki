from dataclasses import dataclass
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventSink
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugin.registry import PluginRegistry
from tanuki.plugin.replies import ReplyChannel
from tanuki.plugin.roles import Observer
from tanuki.plugin.workflow import WorkflowAction
from tanuki.plugins.automation.workflows import routing, triggers
from tanuki.plugins.automation.workflows.capabilities import capabilities
from tanuki.plugins.automation.workflows.code import SandboxExecutor
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError, WorkflowDestinationError
from tanuki.plugins.automation.workflows.events import StepReady
from tanuki.plugins.automation.workflows.library import WorkflowLibrary
from tanuki.plugins.automation.workflows.schema import (
    AgentStep,
    ConnectionCondition,
    OutputStep,
    SimulationCreate,
    SimulationDetail,
    TriggerOption,
    WorkflowCreate,
    WorkflowGraph,
    WorkflowPlan,
)
from tanuki.plugins.automation.workflows.simulation import simulate
from tanuki.proto import BotAccessProtocol, IdentityProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.base import Conversational
from tanuki.schema.events.bot import TurnDelivery
from tanuki.schema.subscription import SubscriptionOrigin
from tanuki.schema.workflow import TimedTrigger, WorkflowResult

MAX_EXAMPLES = 8


@dataclass(frozen=True, kw_only=True)
class ValidWorkflow:
    agents: dict[UUID, Bot]
    signal: TriggerOption | None
    simulation: SimulationDetail | None


class WorkflowValidator:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        plugins: PluginRegistry,
        code: SandboxExecutor,
        access: BotAccessProtocol,
        identities: IdentityProtocol,
        library: WorkflowLibrary,
    ) -> None:
        self.db = db
        self.sink = sink
        self.plugins = plugins
        self.code = code
        self.access = access
        self.identities = identities
        self.library = library

    async def check_plan(self, bot: Bot, user: User, plan: WorkflowPlan) -> None:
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

    async def check(
        self, bot: Bot, user: User, draft: WorkflowCreate, origin: SubscriptionOrigin
    ) -> ValidWorkflow:
        graph = draft.graph
        authored = origin == SubscriptionOrigin.BOT

        self._check_request(draft=draft)
        simulation = _simulation(graph=graph) if graph and authored else None
        if graph is None:
            await self.access.require(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT)

        signal = self._signal(user=user, draft=draft)
        if graph is None:
            return ValidWorkflow(agents={bot.id: bot}, signal=signal, simulation=simulation)

        _check_decisions(graph=graph, signal=signal, bot_id=bot.id, authored=authored)
        self._check_entry(bot=bot, draft=draft, graph=graph, signal=signal)
        self._check_replies(draft=draft, graph=graph, signal=signal)
        agents = await self._agents(bot=bot, user=user, graph=graph)
        await self._check_source(bot=bot, user=user, draft=draft, graph=graph, signal=signal, agents=agents)
        await self._check_outputs(bot=bot, draft=draft, graph=graph)

        return ValidWorkflow(agents=agents, signal=signal, simulation=simulation)

    def _is_timer(self, event_type: str) -> bool:
        kind = self.plugins.events.types.get(event_type)
        return kind is not None and issubclass(kind, TimedTrigger)

    def _check_request(self, draft: WorkflowCreate) -> None:
        requested = draft.subscription
        graph = draft.graph

        if requested.instruction is None and (graph is None or not graph.direct):
            raise InvalidWorkflowError()

        if draft.destination is not None and (
            graph is not None
            or requested.delivery == TurnDelivery.ORIGIN
            or not self._is_timer(event_type=requested.event_type)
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

    def _signal(self, user: User, draft: WorkflowCreate) -> TriggerOption | None:
        kind = self.plugins.events.types.get(draft.subscription.event_type)
        if kind is None or issubclass(kind, Conversational):
            return None

        signal = triggers.option(registry=self.plugins, kind=kind, admin=self.identities.is_admin(user=user))
        if signal is None or draft.graph is None:
            raise InvalidWorkflowError()

        return signal

    def _check_entry(
        self, bot: Bot, draft: WorkflowCreate, graph: WorkflowGraph, signal: TriggerOption | None
    ) -> None:
        requested = draft.subscription
        unattended = signal is not None or self._is_timer(event_type=requested.event_type)

        if graph.direct:
            if not unattended or requested.instruction is not None or requested.delivery != TurnDelivery.NONE:
                raise InvalidWorkflowError()
            return

        primary = graph.roots[0]
        if primary.bot_id != bot.id or primary.instruction != requested.instruction:
            raise InvalidWorkflowError()

        if not unattended and (
            len(graph.roots) > 1 or any(step.delivery == "notification" for step in graph.outputs)
        ):
            raise InvalidWorkflowError()

    def _check_replies(
        self, draft: WorkflowCreate, graph: WorkflowGraph, signal: TriggerOption | None
    ) -> None:
        requested = draft.subscription
        replies = [step for step in graph.outputs if step.delivery == "origin"]
        if len(replies) != int(requested.delivery == TurnDelivery.ORIGIN):
            raise InvalidWorkflowError()

        if not replies:
            return

        reply = replies[0]
        channel = self.plugins.observer(event_type=requested.event_type)
        if reply.inputs != (graph.roots[0].id,) or (
            graph.children(step_id=reply.id)
            and (not isinstance(channel, ReplyChannel) or channel.reply_receipt is None)
        ):
            raise InvalidWorkflowError()

    async def _agents(self, bot: Bot, user: User, graph: WorkflowGraph) -> dict[UUID, Bot]:
        editable = await self.library.editable(user=user)
        if not editable.keys() >= {bot.id, *(step.bot_id for step in graph.agents)}:
            raise InvalidWorkflowError()

        return editable

    async def _check_source(
        self,
        *,
        bot: Bot,
        user: User,
        draft: WorkflowCreate,
        graph: WorkflowGraph,
        signal: TriggerOption | None,
        agents: dict[UUID, Bot],
    ) -> None:
        requested = draft.subscription
        if signal and not triggers.valid(option=signal, draft=requested, bots=set(agents)):
            raise InvalidWorkflowError()

        observer = self.plugins.observer(event_type=requested.event_type)
        unsaved_timer = draft.draft and self._is_timer(event_type=requested.event_type)
        if observer and (unsaved_timer or (signal and signal.requires_connection)):
            refusal = await observer.can_observe(db=self.db, bot=bot, draft=requested)
            if refusal is not None:
                raise InvalidWorkflowError(detail=refusal)

        if graph.code_steps and (
            not self.identities.is_admin(user=user)
            or not all(self.code.supports(step=step) for step in graph.code_steps)
        ):
            raise InvalidWorkflowError()

        if graph.requires_owner:
            await self._check_owner(
                bot=bot, user=user, draft=draft, graph=graph, signal=signal, observer=observer, agents=agents
            )

    async def _check_owner(
        self,
        *,
        bot: Bot,
        user: User,
        draft: WorkflowCreate,
        graph: WorkflowGraph,
        signal: TriggerOption | None,
        observer: Observer | None,
        agents: dict[UUID, Bot],
    ) -> None:
        if (
            (signal and not signal.external_delivery)
            or not observer
            or not observer.supports_external_delivery
        ):
            raise InvalidWorkflowError()

        if draft.draft:
            return

        for identifier in {bot.id, *(step.bot_id for step in graph.agents)}:
            await self.access.require(bot=agents[identifier], user_id=user.id, level=BotAccessLevel.OWNER)

    async def _check_outputs(self, bot: Bot, draft: WorkflowCreate, graph: WorkflowGraph) -> None:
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


def _simulation(graph: WorkflowGraph) -> SimulationDetail:
    simulation = simulate(request=SimulationCreate(graph=graph))
    if simulation.errors:
        raise InvalidWorkflowError(detail=" ".join(simulation.errors))

    return simulation


def _check_decisions(
    graph: WorkflowGraph, signal: TriggerOption | None, bot_id: UUID, authored: bool
) -> None:
    if len(graph.examples) > MAX_EXAMPLES:
        raise InvalidWorkflowError(detail="Use up to eight decision examples in total.")

    for step in graph.agents:
        first = signal is not None and step in graph.roots
        if step.examples:
            _check_examples(graph=graph, step=step, bot_id=bot_id, triggered=signal is not None)
        elif authored and first and _conditions(graph=graph, step=step):
            raise InvalidWorkflowError(detail="Include input and expected examples for both branches.")


def _check_examples(graph: WorkflowGraph, step: AgentStep, bot_id: UUID, triggered: bool) -> None:
    if step.bot_id != bot_id or (not triggered and step in graph.roots):
        raise InvalidWorkflowError(detail="Use event or downstream decisions by the primary bot.")

    if len({case.input for case in step.examples}) != len(step.examples):
        raise InvalidWorkflowError(detail="Each decision example needs a distinct input.")

    for condition in _conditions(graph=graph, step=step):
        branches = {
            routing.matches(
                graph=graph, source=step.id, condition=condition, result=WorkflowResult(text=case.expected)
            )
            for case in step.examples
        }
        if branches != {True, False}:
            raise InvalidWorkflowError(detail="Exercise both sides of each decision condition.")


def _conditions(graph: WorkflowGraph, step: AgentStep) -> list[ConnectionCondition]:
    return [
        child.input_conditions[step.id]
        for child in graph.children(step_id=step.id)
        if step.id in child.input_conditions
    ]

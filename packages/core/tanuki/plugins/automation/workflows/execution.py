from dataclasses import dataclass
from uuid import UUID

from tanuki.lib.clock import utc_now
from tanuki.lib.hooks import HookContext
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.lib.plugin import ReplyChannel, WorkflowAction
from tanuki.lib.registry import PluginRegistry
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.workflows import queries, results, triggers
from tanuki.plugins.automation.workflows.events import (
    ActionRequested,
    NotificationDelivered,
    StepCompleted,
    StepReady,
    StepSkipped,
)
from tanuki.plugins.automation.workflows.models import WorkflowDefinition
from tanuki.plugins.automation.workflows.proto import WorkflowCodeProtocol
from tanuki.plugins.automation.workflows.schema import AgentStep, CodeStep, OutputStep, WorkflowGraph
from tanuki.plugins.automation.workflows.source import WorkflowSource
from tanuki.proto import BotAccessProtocol, IdentityProtocol
from tanuki.queries.bot import find_bot_by_id
from tanuki.queries.connection import find_bot_connection
from tanuki.queries.control import find_control
from tanuki.queries.subscription import find_subscription
from tanuki.queries.user import find_user
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnRequested, TurnDelivery
from tanuki.schema.workflow import (
    WorkflowInvocation,
    WorkflowReceiptMixin,
    WorkflowResult,
    WorkflowSignal,
    WorkflowStepRun,
)


async def _dispatch(
    *,
    context: HookContext,
    subscription: Subscription,
    run_id: UUID,
    step: AgentStep,
    result_ids: tuple[UUID | None, ...],
    trigger: Event | None = None,
) -> None:
    route = f"{subscription.id}:{step.id}"
    await context.events.emit(
        event=StepReady(
            key=f"{StepReady.type}:{run_id}:{route}",
            workflow_id=subscription.id,
            run_id=run_id,
            step_id=step.id,
            route=route,
            bot_id=step.bot_id,
            result_ids=result_ids,
            isolated=bool(step.examples),
            trigger_type=trigger.type if trigger else None,
            trigger_details=triggers.details(event=trigger) if trigger else None,
        )
    )


async def _authorized(
    context: HookContext,
    access: BotAccessProtocol,
    definition: WorkflowDefinition,
    source: UUID | None = None,
) -> Subscription | None:
    if definition.graph is None:
        return None
    bot_ids = {definition.bot_id, *(step.bot_id for step in definition.graph.agents)}
    if source is not None:
        bot_ids.add(source)
    subscription = await find_subscription(db=context.db, subscription_id=definition.subscription_id)
    if (
        subscription is None
        or subscription.created_by_user_id is None
        or (subscription.expires_at is not None and subscription.expires_at <= utc_now())
    ):
        return None
    for identifier in bot_ids:
        policy = await find_control(db=context.db, bot_id=identifier)
        if policy and policy.paused:
            return None
    bots = await queries.list_workflow_bots(db=context.db, bot_ids=bot_ids)
    levels = await access.levels(bots=bots, user_id=subscription.created_by_user_id)
    if definition.graph.requires_owner and any(
        levels.get(identifier) != BotAccessLevel.OWNER for identifier in bot_ids
    ):
        return None
    if any(
        levels.get(identifier) not in {BotAccessLevel.EDIT, BotAccessLevel.OWNER} for identifier in bot_ids
    ):
        return None
    return subscription


async def _connected(context: HookContext, event: WorkflowSignal, bot_id: UUID) -> bool:
    if bot_id != event.bot_id:
        return False
    assignment = await find_bot_connection(db=context.db, bot_id=bot_id, plugin=event.type.partition(".")[0])
    return (
        assignment is not None
        and BotConnectionVersion.model_validate(assignment, from_attributes=True) == event.binding
    )


async def authorized_event(
    *,
    subscription_id: UUID,
    event: Event,
    context: HookContext,
    access: BotAccessProtocol,
    identities: IdentityProtocol,
) -> tuple[Subscription, WorkflowGraph] | None:
    definition = await queries.find_definition(db=context.db, subscription_id=subscription_id)
    if not definition or not definition.graph:
        return None
    source = getattr(event, "bot_id", None)
    scheduled = isinstance(event, Conversational) and event.workflow_only
    admin = not scheduled and triggers.requires_admin(kind=type(event))
    subscription = await _authorized(
        context=context,
        access=access,
        definition=definition,
        source=source if not admin and isinstance(source, UUID) else None,
    )
    if (
        not subscription
        or not subscription.created_by_user_id
        or subscription.event_type != event.type
        or (not scheduled and not triggers.matches(event=event, subscription=subscription))
    ):
        return None
    if isinstance(event, WorkflowSignal) and not await _connected(
        context=context, event=event, bot_id=subscription.bot_id
    ):
        return None
    if admin:
        user = await find_user(db=context.db, user_id=subscription.created_by_user_id)
        if not user or not identities.is_admin(user=user):
            return None

    return subscription, definition.graph


async def start_event(
    *,
    subscription_id: UUID,
    event: Event,
    context: HookContext,
    access: BotAccessProtocol,
    identities: IdentityProtocol,
) -> None:
    authorized = await authorized_event(
        subscription_id=subscription_id, event=event, context=context, access=access, identities=identities
    )
    if authorized is None:
        return
    subscription, graph = authorized
    if graph.direct:
        trigger = graph.trigger
        text = trigger.text or triggers.details(event=event)
        if isinstance(event, WorkflowSignal):
            text = text.replace("{event}", event.message)
        await results.complete(
            context=context,
            bot_id=subscription.bot_id,
            step=WorkflowStepRun(workflow_id=subscription.id, run_id=event.id, step_id=trigger.id),
            result=WorkflowResult(text=text),
        )
        return

    for step in graph.roots:
        await _dispatch(
            context=context,
            subscription=subscription,
            run_id=event.id,
            step=step,
            result_ids=(),
            trigger=event,
        )


async def start_branches(event: BotTurnRequested, context: HookContext, access: BotAccessProtocol) -> None:
    if event.subscription_id is None:
        return
    definition = await queries.find_definition(db=context.db, subscription_id=event.subscription_id)
    if not definition or not definition.graph or len(definition.graph.roots) <= 1:
        return
    subscription = await _authorized(
        context=context,
        access=access,
        definition=definition,
    )
    if not subscription:
        return
    for step in definition.graph.roots[1:]:
        await _dispatch(
            context=context, subscription=subscription, run_id=event.origin_event_id, step=step, result_ids=()
        )


async def _locate(event: BotTurnCompleted, context: HookContext) -> tuple[UUID, UUID, str | None] | None:
    if event.causation_id is None:
        return None
    request = await context.store.get_event(db=context.db, event_id=event.causation_id)
    if not isinstance(request, BotTurnRequested) or request.subscription_id is None:
        return None
    if not WorkflowSource.owns_turn(origin=request.origin_plugin):
        return request.subscription_id, request.origin_event_id, None
    ready = await context.store.get_event(db=context.db, event_id=request.origin_event_id)
    if not isinstance(ready, StepReady):
        return None
    return ready.workflow_id, ready.run_id, ready.step_id


async def finish_turn(
    event: BotTurnCompleted, context: HookContext, access: BotAccessProtocol, plugins: PluginRegistry
) -> None:
    location = await _locate(event=event, context=context)
    if location is None:
        return
    workflow_id, run_id, step_id = location
    definition = await queries.find_definition(db=context.db, subscription_id=workflow_id)
    if not definition or not definition.graph:
        return
    if not await _authorized(context=context, access=access, definition=definition):
        return

    if step_id is None and definition.graph.direct:
        return
    source = step_id or definition.graph.roots[0].id
    if not any(agent.id == source and agent.bot_id == event.bot_id for agent in definition.graph.agents):
        return
    step = WorkflowStepRun(workflow_id=workflow_id, run_id=run_id, step_id=source)
    decision = next((item for item in definition.graph.decisions if item.id == source), None)
    if decision and event.text not in {case.expected for case in decision.examples}:
        await results.block(context=context, step=step, bot_id=event.bot_id)
        return
    await results.complete(context=context, step=step, bot_id=event.bot_id)
    if step_id is None:
        await _finish_reply(event=event, context=context, plugins=plugins, graph=definition.graph, step=step)


async def _finish_reply(
    *,
    event: BotTurnCompleted,
    context: HookContext,
    plugins: PluginRegistry,
    graph: WorkflowGraph,
    step: WorkflowStepRun,
) -> None:
    reply = next((output for output in graph.outputs if output.delivery == "origin"), None)
    if reply is None:
        return
    output = step.model_copy(update={"step_id": reply.id})
    if event.silent:
        await context.events.emit(
            event=StepSkipped(key=output.key(event_type=StepSkipped.type), step=output, bot_id=event.bot_id)
        )
        return
    channel = plugins.plugins.get(event.origin_plugin or "")
    if isinstance(channel, ReplyChannel) and channel.reply_receipt is None:
        await results.complete(context=context, step=output, bot_id=event.bot_id)


async def advance(
    event: StepCompleted | StepSkipped, context: HookContext, access: BotAccessProtocol
) -> None:
    if event.step is None:
        return
    source = event.step
    definition = await queries.find_definition(db=context.db, subscription_id=source.workflow_id, lock=True)
    if not definition or not definition.graph:
        return
    subscription = await _authorized(context=context, access=access, definition=definition)
    if subscription is None:
        return

    for target in definition.graph.children(step_id=source.step_id):
        step = WorkflowStepRun(workflow_id=source.workflow_id, run_id=source.run_id, step_id=target.id)
        result_ids = await results.dependencies(
            context=context, step=step, graph=definition.graph, target=target
        )
        if result_ids is None:
            continue
        if not any(result_ids):
            await context.events.emit(
                event=StepSkipped(
                    key=step.key(event_type=StepSkipped.type),
                    step=step,
                    bot_id=target.bot_id if isinstance(target, AgentStep) else subscription.bot_id,
                )
            )
            continue
        if isinstance(target, AgentStep):
            if target.bot_id != subscription.bot_id:
                origin = await context.store.get_event(db=context.db, event_id=source.run_id)
                if origin is None or (
                    isinstance(origin, Conversational)
                    and origin.memory_actor_id != PUBLIC_MEMORY_ACTOR
                    and subscription.event_type != "schedules.trigger.fired"
                ):
                    await results.block(context=context, step=step, bot_id=subscription.bot_id)
                    continue
            await _dispatch(
                context=context,
                subscription=subscription,
                run_id=source.run_id,
                step=target,
                result_ids=result_ids,
            )
        elif isinstance(target, CodeStep) or target.delivery != "origin":
            await context.events.emit(
                event=ActionRequested(
                    key=step.key(event_type=ActionRequested.type),
                    step=step,
                    kind=target.kind,
                    result_ids=result_ids,
                )
            )


async def _deliver(
    *,
    context: HookContext,
    plugins: PluginRegistry,
    subscription: Subscription,
    target: OutputStep,
    invocation: WorkflowInvocation,
    needs_receipt: bool,
) -> bool:
    observer = plugins.observer(event_type=subscription.event_type)
    destination = plugins.plugins.get(target.plugin)
    origin = await context.store.get_event(db=context.db, event_id=invocation.step.run_id)
    bot = await find_bot_by_id(db=context.db, bot_id=subscription.bot_id)
    if (
        not bot
        or not observer
        or not observer.supports_external_delivery
        or not isinstance(destination, WorkflowAction)
        or (needs_receipt and destination.delivery_receipt is None)
        or not origin
        or origin.type != subscription.event_type
        or not invocation.text().strip()
    ):
        return False
    if isinstance(origin, WorkflowSignal) and not await _connected(
        context=context, event=origin, bot_id=bot.id
    ):
        return False
    source = await observer.related_event(events=context.events, event=origin, bot=bot)
    request = await destination.plan_action(
        events=context.events, bot=bot, target=target.target, invocation=invocation, source=source
    )
    if request is None:
        return False
    key = invocation.step.key(event_type=request.type)
    await context.events.emit(event=request.model_copy(update={"key": key}))
    if destination.delivery_receipt is None:
        await results.complete(
            context=context, step=invocation.step, bot_id=bot.id, result=invocation.result()
        )
    return True


@dataclass(frozen=True)
class PendingAction:
    subscription: Subscription
    user_id: UUID
    graph: WorkflowGraph
    target: CodeStep | OutputStep
    invocation: WorkflowInvocation


async def _prepare(
    event: ActionRequested, context: HookContext, access: BotAccessProtocol
) -> PendingAction | None:
    step = event.step
    definition = await queries.find_definition(db=context.db, subscription_id=step.workflow_id)
    if not definition or not definition.graph:
        return None
    subscription = await _authorized(context=context, access=access, definition=definition)
    if not subscription or not subscription.created_by_user_id:
        await results.block(context=context, step=step, bot_id=definition.bot_id)
        return None
    target = next((item for item in definition.graph.steps if item.id == step.step_id), None)
    if not isinstance(target, (CodeStep, OutputStep)) or target.kind != event.kind:
        return None
    invocation = await results.resolve(
        store=context.store, db=context.db, step=step, result_ids=event.result_ids, inputs=target.inputs
    )
    if invocation is None:
        await results.block(context=context, step=step, bot_id=subscription.bot_id)
        return None

    return PendingAction(
        subscription=subscription,
        user_id=subscription.created_by_user_id,
        graph=definition.graph,
        target=target,
        invocation=invocation.model_copy(update={"title": definition.title}),
    )


async def run_code(
    *,
    event: ActionRequested,
    context: HookContext,
    access: BotAccessProtocol,
    identities: IdentityProtocol,
    plugins: PluginRegistry,
    code: WorkflowCodeProtocol,
) -> None:
    action = await _prepare(event=event, context=context, access=access)
    if not action or not isinstance(action.target, CodeStep):
        return

    user = await find_user(db=context.db, user_id=action.user_id)
    observer = plugins.observer(event_type=action.subscription.event_type)
    result = None
    if user and identities.is_admin(user=user) and observer and observer.supports_external_delivery:
        result = await code.run(step=action.target, invocation=action.invocation)

    if result is None:
        await results.block(context=context, step=event.step, bot_id=action.subscription.bot_id)
    else:
        await results.complete(
            context=context, step=event.step, bot_id=action.subscription.bot_id, result=result
        )


async def deliver(
    event: ActionRequested, context: HookContext, access: BotAccessProtocol, plugins: PluginRegistry
) -> None:
    action = await _prepare(event=event, context=context, access=access)
    if not action or not isinstance(action.target, OutputStep):
        return

    target = action.target
    invocation = action.invocation
    step = event.step
    bot_id = action.subscription.bot_id
    if target.delivery == "plugin":
        if not await _deliver(
            context=context,
            plugins=plugins,
            subscription=action.subscription,
            target=target,
            invocation=invocation.model_copy(update={"title": target.title or invocation.title}),
            needs_receipt=bool(action.graph.children(step_id=step.step_id)),
        ):
            await results.block(context=context, step=step, bot_id=bot_id)
    elif target.delivery in {"notification", "activity"}:
        if target.delivery == "notification":
            await context.events.emit(
                event=NotificationDelivered(
                    key=step.key(event_type=NotificationDelivered.type),
                    workflow_id=step.workflow_id,
                    bot_id=bot_id,
                    user_id=action.user_id,
                    title=target.title or invocation.title,
                    text=invocation.text(),
                )
            )
        await results.complete(context=context, step=step, bot_id=bot_id, result=invocation.result())


async def _reply_step(
    event: WorkflowReceiptMixin, request: BotTurnCompleted, context: HookContext, plugins: PluginRegistry
) -> WorkflowStepRun | None:
    channel = plugins.plugins.get(request.origin_plugin or "")
    if (
        request.delivery != TurnDelivery.ORIGIN
        or request.silent
        or request.bot_id != event.bot_id
        or not isinstance(channel, ReplyChannel)
        or channel.reply_receipt is not type(event)
    ):
        return None
    location = await _locate(event=request, context=context)
    if not location:
        return None
    workflow_id, run_id, _ = location
    definition = await queries.find_definition(db=context.db, subscription_id=workflow_id)
    if not definition or not definition.graph or definition.bot_id != event.bot_id:
        return None
    output = next((item for item in definition.graph.outputs if item.delivery == "origin"), None)
    if not output:
        return None
    return WorkflowStepRun(workflow_id=workflow_id, run_id=run_id, step_id=output.id)


async def _delivery_step(
    event: WorkflowReceiptMixin, request: Event, context: HookContext, plugins: PluginRegistry
) -> WorkflowStepRun | None:
    if not request.causation_id:
        return None
    action = await context.store.get_event(db=context.db, event_id=request.causation_id)
    if (
        not isinstance(action, ActionRequested)
        or action.kind != "output"
        or request.key != action.step.key(event_type=request.type)
    ):
        return None
    definition = await queries.find_definition(db=context.db, subscription_id=action.step.workflow_id)
    if not definition or not definition.graph or definition.bot_id != event.bot_id:
        return None
    output = next((item for item in definition.graph.outputs if item.id == action.step.step_id), None)
    if not output or output.delivery != "plugin":
        return None
    destination = plugins.plugins.get(output.plugin)
    if not isinstance(destination, WorkflowAction) or destination.delivery_receipt is not type(event):
        return None
    return action.step


async def confirm(event: Event, context: HookContext, plugins: PluginRegistry) -> None:
    if not isinstance(event, WorkflowReceiptMixin) or not event.causation_id:
        return
    request = await context.store.get_event(db=context.db, event_id=event.causation_id)
    if not request:
        return
    if isinstance(request, BotTurnCompleted):
        step = await _reply_step(event=event, request=request, context=context, plugins=plugins)
    else:
        step = await _delivery_step(event=event, request=request, context=context, plugins=plugins)
    if step is not None:
        await results.complete(
            context=context, step=step, bot_id=event.bot_id, result=event.workflow_result()
        )

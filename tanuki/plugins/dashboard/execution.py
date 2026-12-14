from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.events import EventStore
from tanuki.lib.hooks import HookContext
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.lib.plugin import WorkflowDestination
from tanuki.lib.registry import PluginRegistry
from tanuki.models.subscription import Subscription
from tanuki.plugins.dashboard import queries, triggers
from tanuki.plugins.dashboard.events import NotificationDelivered, StepBlocked, StepCompleted, StepReady
from tanuki.plugins.dashboard.models import WorkflowLayout
from tanuki.plugins.dashboard.schema import AgentStep, ConnectedStep, OutputStep
from tanuki.proto import BotAccessProtocol, IdentityProtocol
from tanuki.queries.bot import find_bot_by_id
from tanuki.queries.subscription import find_subscription
from tanuki.queries.user import find_user
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnRequested


def _result_key(workflow_id: UUID, run_id: UUID, step_id: str) -> str:
    return f"{StepCompleted.type}:{workflow_id}:{run_id}:{step_id}"


async def _dispatch(
    *,
    context: HookContext,
    subscription: Subscription,
    run_id: UUID,
    step: AgentStep,
    results: tuple[UUID, ...],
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
            result_ids=results,
            trigger_type=trigger.type if trigger else None,
            trigger_details=triggers.details(event=trigger) if trigger else None,
        )
    )


async def _authorized(
    context: HookContext, access: BotAccessProtocol, layout: WorkflowLayout, source: UUID | None = None
) -> Subscription | None:
    if layout.graph is None:
        return None
    bot_ids = {step.bot_id for step in layout.graph.agents}
    if source is not None:
        bot_ids.add(source)
    subscription = await find_subscription(db=context.db, subscription_id=layout.subscription_id)
    if subscription is None or subscription.created_by_user_id is None:
        return None
    bots = await queries.list_workflow_bots(db=context.db, bot_ids=bot_ids)
    levels = await access.levels(bots=bots, user_id=subscription.created_by_user_id)
    if any(output.delivery == "plugin" for output in layout.graph.outputs) and any(
        levels.get(identifier) != BotAccessLevel.OWNER for identifier in bot_ids
    ):
        return None
    if any(
        levels.get(identifier) not in {BotAccessLevel.EDIT, BotAccessLevel.OWNER} for identifier in bot_ids
    ):
        return None
    return subscription


async def start_event(
    *,
    subscription_id: UUID,
    event: Event,
    context: HookContext,
    access: BotAccessProtocol,
    identities: IdentityProtocol,
) -> None:
    layout = await queries.find_layout(db=context.db, subscription_id=subscription_id)
    if not layout or not layout.graph:
        return
    source = getattr(event, "bot_id", None)
    admin = triggers.requires_admin(kind=type(event))
    subscription = await _authorized(
        context=context,
        access=access,
        layout=layout,
        source=source if not admin and isinstance(source, UUID) else None,
    )
    if (
        not subscription
        or not subscription.created_by_user_id
        or not triggers.matches(event=event, subscription=subscription)
    ):
        return
    if admin:
        user = await find_user(db=context.db, user_id=subscription.created_by_user_id)
        if not user or not identities.is_admin(user=user):
            return

    for step in layout.graph.roots:
        await _dispatch(
            context=context, subscription=subscription, run_id=event.id, step=step, results=(), trigger=event
        )


async def start_branches(event: BotTurnRequested, context: HookContext, access: BotAccessProtocol) -> None:
    if event.subscription_id is None:
        return
    layout = await queries.find_layout(db=context.db, subscription_id=event.subscription_id)
    if not layout or not layout.graph or len(layout.graph.roots) <= 1:
        return
    subscription = await _authorized(
        context=context,
        access=access,
        layout=layout,
    )
    if not subscription:
        return
    for step in layout.graph.roots[1:]:
        await _dispatch(
            context=context, subscription=subscription, run_id=event.origin_event_id, step=step, results=()
        )


async def _results(
    context: HookContext, workflow_id: UUID, run_id: UUID, step: ConnectedStep
) -> tuple[UUID, ...] | None:
    results = []
    for source in step.inputs:
        key = _result_key(workflow_id=workflow_id, run_id=run_id, step_id=source)
        marker = await context.store.find_event(db=context.db, key=key)
        if not isinstance(marker, StepCompleted):
            return None
        results.append(marker.result_id)
    return tuple(results)


async def result_text(store: EventStore, db: AsyncSession, results: tuple[UUID, ...]) -> str | None:
    texts = []
    for identifier in results:
        reply = await store.get_event(db=db, event_id=identifier)
        if not isinstance(reply, BotTurnCompleted):
            return None
        texts.append(reply.text)
    if len(texts) == 1:
        return texts[0]
    return "\n\n".join(f"Result {index}\n{text}" for index, text in enumerate(texts, start=1))


async def _locate(event: BotTurnCompleted, context: HookContext) -> tuple[UUID, UUID, str | None] | None:
    if event.causation_id is None:
        return None
    request = await context.store.get_event(db=context.db, event_id=event.causation_id)
    if not isinstance(request, BotTurnRequested) or request.subscription_id is None:
        return None
    if request.origin_plugin != "dashboard":
        return request.subscription_id, request.origin_event_id, None
    ready = await context.store.get_event(db=context.db, event_id=request.origin_event_id)
    if not isinstance(ready, StepReady):
        return None
    return ready.workflow_id, ready.run_id, ready.step_id


async def _deliver(
    *,
    context: HookContext,
    plugins: PluginRegistry,
    subscription: Subscription,
    run_id: UUID,
    target: OutputStep,
    results: tuple[UUID, ...],
) -> None:
    observer = plugins.observer(event_type=subscription.event_type)
    destination = plugins.plugins.get(target.plugin)
    origin = await context.store.get_event(db=context.db, event_id=run_id)
    bot = await find_bot_by_id(db=context.db, bot_id=subscription.bot_id)
    if (
        bot
        and observer
        and observer.supports_external_delivery
        and isinstance(destination, WorkflowDestination)
        and origin
        and origin.type == subscription.event_type
    ):
        text = await result_text(store=context.store, db=context.db, results=results)
        if text is not None and text.strip():
            source = await observer.related_event(events=context.events, event=origin, bot=bot)
            request = await destination.plan_delivery(
                events=context.events, bot=bot, target=target.target, text=text, source=source
            )
            if request:
                key = f"{request.type}:{subscription.id}:{run_id}:{target.id}"
                await context.events.emit(event=request.model_copy(update={"key": key}))
                return

    await context.events.emit(
        event=StepBlocked(
            key=f"{StepBlocked.type}:{subscription.id}:{run_id}:{target.id}",
            bot_id=subscription.bot_id,
            workflow_id=subscription.id,
            step_id=target.id,
        )
    )


async def advance(
    event: BotTurnCompleted, context: HookContext, access: BotAccessProtocol, plugins: PluginRegistry
) -> None:
    location = await _locate(event=event, context=context)
    if location is None:
        return
    workflow_id, run_id, step_id = location
    layout = await queries.find_layout(db=context.db, subscription_id=workflow_id, lock=True)
    if not layout or not layout.graph:
        return
    subscription = await _authorized(
        context=context,
        access=access,
        layout=layout,
    )
    if subscription is None:
        return

    graph = layout.graph
    source = step_id or graph.roots[0].id
    restricted = False
    if subscription.event_type != "schedules.trigger.fired" and any(
        step.bot_id != subscription.bot_id for step in graph.agents
    ):
        origin = await context.store.get_event(db=context.db, event_id=run_id)
        restricted = origin is None or (
            isinstance(origin, Conversational) and origin.memory_actor_id != PUBLIC_MEMORY_ACTOR
        )
    await context.events.emit(
        event=StepCompleted(
            key=_result_key(workflow_id=workflow_id, run_id=run_id, step_id=source),
            bot_id=event.bot_id,
            result_id=event.id,
        )
    )
    for target in graph.steps:
        if not isinstance(target, ConnectedStep) or source not in target.inputs:
            continue
        results = await _results(context=context, workflow_id=workflow_id, run_id=run_id, step=target)
        if results is None:
            continue
        if isinstance(target, AgentStep):
            if restricted and target.bot_id != subscription.bot_id:
                await context.events.emit(
                    event=StepBlocked(
                        key=f"{StepBlocked.type}:{workflow_id}:{run_id}:{target.id}",
                        bot_id=subscription.bot_id,
                        workflow_id=workflow_id,
                        step_id=target.id,
                    )
                )
                continue
            await _dispatch(
                context=context, subscription=subscription, run_id=run_id, step=target, results=results
            )
        elif isinstance(target, OutputStep) and target.delivery == "plugin":
            await _deliver(
                context=context,
                plugins=plugins,
                subscription=subscription,
                run_id=run_id,
                target=target,
                results=results,
            )
        elif (
            isinstance(target, OutputStep)
            and target.delivery == "notification"
            and subscription.created_by_user_id
        ):
            text = await result_text(store=context.store, db=context.db, results=results)
            if text is not None and text:
                await context.events.emit(
                    event=NotificationDelivered(
                        key=f"{NotificationDelivered.type}:{workflow_id}:{run_id}:{target.id}",
                        workflow_id=workflow_id,
                        bot_id=subscription.bot_id,
                        user_id=subscription.created_by_user_id,
                        title=target.title or layout.title,
                        text=text,
                    )
                )

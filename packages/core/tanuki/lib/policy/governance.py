from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.control import ControlStoppedError
from tanuki.lib.clock import utc_now
from tanuki.plugin.turn import ResourceFact, ResourceRule, SubscriptionRule, ToolRequirements
from tanuki.queries import connection, control, subscription
from tanuki.schema.connection import BotConnectionVersion, JsonObject
from tanuki.schema.control import ControlUpdate
from tanuki.schema.events.base import Event
from tanuki.schema.permission import Decision, ToolPermission
from tanuki.schema.subscription import SubscriptionOperator


async def authorize(
    *,
    db: AsyncSession,
    bot_id: UUID,
    plugin: str | None,
    binding: BotConnectionVersion | None,
    permission: ToolPermission,
    arguments: JsonObject,
    requirements: ToolRequirements,
    origin: Event | None,
) -> Decision:
    stored = await control.find_control(db=db, bot_id=bot_id)
    policy = ControlUpdate.model_validate(stored, from_attributes=True) if stored else ControlUpdate()
    decision = policy.decision(plugin=plugin, tool=permission.name, binding=binding)
    if policy.paused or decision == Decision.DENY:
        return Decision.DENY

    if not accepts(
        arguments=arguments, permission=permission, policy=policy, plugin=plugin, requirements=requirements
    ):
        return Decision.DENY

    if binding is not None:
        current = (
            await connection.find_bot_connection(db=db, bot_id=bot_id, plugin=plugin)
            if plugin is not None
            else None
        )
        if current is None or BotConnectionVersion.model_validate(current, from_attributes=True) != binding:
            return Decision.DENY
    if requirements.subscription is not None and not await subscribed(
        db=db, bot_id=bot_id, rule=requirements.subscription, origin=origin, arguments=arguments
    ):
        return Decision.DENY
    if requirements.resource and not await matches_resource(
        resource=requirements.resource, arguments=arguments
    ):
        return Decision.DENY
    return decision


def accepts(
    *,
    arguments: JsonObject,
    permission: ToolPermission,
    policy: ControlUpdate,
    plugin: str | None,
    requirements: ToolRequirements,
) -> bool:
    if permission.arguments is not None and not arguments.keys() <= permission.arguments:
        return False
    if any(
        arguments.get(key) != value or type(arguments.get(key)) is not type(value)
        for key, value in {**requirements.enforced, **permission.enforced}.items()
    ):
        return False

    grant = policy.grant(plugin=plugin, tool=permission.name) if plugin is not None else None
    rules = (*permission.constraints, *requirements.constraints, *(grant.constraints if grant else ()))
    return all(rule.accepts(arguments=arguments) for rule in rules)


async def matches_resource(resource: ResourceRule, arguments: JsonObject) -> bool:
    reference = arguments.get(resource.argument)
    if not isinstance(reference, str):
        return False
    found = await resource.lookup(reference)
    if isinstance(found, ResourceFact):
        arguments[resource.argument] = found.identity
        if resource.values is not None and not resource.values.issuperset(found.additional_scopes):
            return False
        value = found.scope
    else:
        value = found
    if resource.values is not None and value not in resource.values:
        return False
    return resource.different_from is None or (
        resource.different_from in arguments and value != arguments[resource.different_from]
    )


async def subscribed(
    *,
    db: AsyncSession,
    bot_id: UUID,
    rule: SubscriptionRule,
    origin: Event | None,
    arguments: JsonObject,
) -> bool:
    group = arguments.get(rule.group)
    target = arguments.get(rule.target)
    if not isinstance(group, str) or not isinstance(target, str):
        return False
    if origin is not None and origin.type == rule.event_type:
        source = origin.model_dump()
        if source.get(rule.group) == group and source.get(rule.target) == target:
            return True

    for item in await subscription.list_active_subscriptions(
        db=db, bot_id=bot_id, event_type=rule.event_type, now=utc_now()
    ):
        filters = [
            condition for condition in item.filter.conditions if condition.field in {rule.group, rule.target}
        ]
        if not any(condition.field == rule.group for condition in filters):
            continue
        if all(
            condition.operator == SubscriptionOperator.EQUALS
            and condition.value == arguments[condition.field]
            for condition in filters
        ):
            return True
    return False


async def require_delivery(
    *,
    db: AsyncSession,
    bot_id: UUID,
    plugin: str,
    permission: ToolPermission,
    arguments: JsonObject,
    binding: BotConnectionVersion | None = None,
    requirements: ToolRequirements,
) -> None:
    decision = await authorize(
        db=db,
        bot_id=bot_id,
        plugin=plugin,
        binding=binding,
        permission=permission,
        arguments=arguments,
        requirements=requirements,
        origin=None,
    )
    if decision != Decision.ALLOW:
        raise ControlStoppedError("Workflow delivery requires an explicit grant without interactive approval")

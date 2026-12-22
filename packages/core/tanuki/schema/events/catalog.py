from collections.abc import Mapping, Sequence

from pydantic import JsonValue

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.schema.events.api import ApiMessageReceived, McpCallCompleted, McpCallReceived
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    BotAccessGranted,
    BotAccessRevoked,
    BotAvatarChanged,
    BotConnectionAssigned,
    BotConnectionUnassigned,
    BotCreated,
    BotDeleted,
    BotNoticeFailed,
    BotNoticePosted,
    BotNoticeRequested,
    BotReplyFailed,
    BotReplyPosted,
    BotSkillDeleted,
    BotSkillUpdated,
    BotSubscriptionCreated,
    BotSubscriptionDeleted,
    BotToolCalled,
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnRequested,
    BotTurnResumed,
    BotTurnSkipped,
    BotUpdated,
)
from tanuki.schema.events.connection import ConnectionCreated, ConnectionDeleted, ConnectionUpdated
from tanuki.schema.events.control import (
    ApprovalDecided,
    ApprovalRequested,
    ControlUpdated,
    OperationBlocked,
    WorkerUpdated,
)
from tanuki.schema.events.tanuki import (
    HookFailed,
    HookFailureResolved,
    HookRecovered,
    HookRetryRequested,
    ScheduleFired,
    TanukiStarted,
)
from tanuki.schema.events.user import UserCreated, UserIdentityLinked

CORE_EVENTS = (
    ControlUpdated,
    WorkerUpdated,
    OperationBlocked,
    ApprovalDecided,
    ApprovalRequested,
    ApiMessageReceived,
    McpCallReceived,
    McpCallCompleted,
    BotCreated,
    BotUpdated,
    BotAvatarChanged,
    BotDeleted,
    BotAccessGranted,
    BotAccessRevoked,
    BotSubscriptionCreated,
    BotSubscriptionDeleted,
    BotConnectionAssigned,
    BotConnectionUnassigned,
    BotSkillUpdated,
    BotSkillDeleted,
    BotTurnRequested,
    BotTurnResumed,
    BotTurnCompleted,
    BotTurnSkipped,
    BotTurnFailed,
    BotToolCalled,
    BotReplyFailed,
    BotReplyPosted,
    BotNoticeRequested,
    BotNoticeFailed,
    BotNoticePosted,
    ConnectionCreated,
    ConnectionUpdated,
    ConnectionDeleted,
    TanukiStarted,
    ScheduleFired,
    HookFailed,
    HookRecovered,
    HookRetryRequested,
    HookFailureResolved,
    UserCreated,
    UserIdentityLinked,
)


class EventCatalog:
    def __init__(self) -> None:
        self.types: dict[str, type[Event]] = {}
        self.register(events=CORE_EVENTS)

    def register(self, events: Sequence[type[Event]]) -> None:
        offered = {event.type: event for event in events}

        if len(offered) != len(events) or self.types.keys() & offered.keys():
            raise PluginRegistrationError(f"duplicate event type in {sorted(offered)}")

        self.types.update(offered)

    def parse(self, event_type: str, payload: Mapping[str, JsonValue]) -> Event:
        if event_type == BotTurnRequested.type and "max_concurrency" in payload:
            payload = {key: value for key, value in payload.items() if key != "max_concurrency"}
        elif event_type == ScheduleFired.type and "slot" in payload and "at" not in payload:
            payload = {key: value for key, value in payload.items() if key != "slot"}
            payload["at"] = payload.get("occurred_at")

        return self.types[event_type].model_validate(payload)

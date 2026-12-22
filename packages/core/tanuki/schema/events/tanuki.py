from datetime import datetime
from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class TanukiStarted(Event):
    type: ClassVar[str] = "tanuki.started"
    trigger_fields: ClassVar[tuple[str, ...]] = ("version",)

    version: str


class ScheduleFired(Event):
    type: ClassVar[str] = "schedule.fired"
    starts_workflows: ClassVar[bool] = False

    name: str
    at: datetime


class HookFailed(Event):
    type: ClassVar[str] = "tanuki.hook.failed"
    trigger_fields: ClassVar[tuple[str, ...]] = ("hook", "attempts")

    event_id: UUID
    hook: str
    attempts: int
    error: str
    operation: str | None = None
    operation_id: UUID | None = None


class HookRecovered(Event):
    type: ClassVar[str] = "tanuki.hook.recovered"
    starts_workflows: ClassVar[bool] = False

    event_id: UUID
    hook: str
    attempts: int
    error: str


class HookRetryRequested(Event):
    type: ClassVar[str] = "tanuki.hook_retry.requested"

    failure_id: UUID
    requested_by: UUID


class HookFailureResolved(Event):
    type: ClassVar[str] = "tanuki.hook_failure.resolved"

    failure_id: UUID
    resolved_by: UUID

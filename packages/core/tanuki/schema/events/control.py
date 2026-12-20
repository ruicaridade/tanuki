from typing import ClassVar
from uuid import UUID

from tanuki.schema.control import ControlUpdate
from tanuki.schema.events.base import Event


class ControlUpdated(Event):
    type: ClassVar[str] = "bot.control.updated"
    bot_id: UUID
    user_id: UUID
    policy: ControlUpdate


class OperationBlocked(Event):
    type: ClassVar[str] = "bot.operation.blocked"
    bot_id: UUID
    hook: str


class ApprovalRequested(Event):
    type: ClassVar[str] = "bot.approval.requested"
    bot_id: UUID
    approval_id: UUID
    tool: str


class ApprovalDecided(Event):
    type: ClassVar[str] = "bot.approval.decided"
    bot_id: UUID
    approval_id: UUID
    user_id: UUID
    approved: bool
    workflow_id: str


class WorkerUpdated(Event):
    type: ClassVar[str] = "runtime.worker.updated"
    worker: UUID
    runtime: str | None = None
    harness: str
    user_id: UUID
    state: str

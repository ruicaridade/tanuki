from typing import ClassVar
from uuid import UUID

from tanuki.schema.control import ControlUpdate
from tanuki.schema.events.base import BotEvent, Event


class ControlUpdated(BotEvent):
    type: ClassVar[str] = "bot.control.updated"
    user_id: UUID
    policy: ControlUpdate


class OperationBlocked(BotEvent):
    type: ClassVar[str] = "bot.operation.blocked"
    hook: str


def approval_key(approval_id: UUID) -> str:
    return f"{ApprovalRequested.type}:{approval_id}"


class ApprovalRequested(BotEvent):
    type: ClassVar[str] = "bot.approval.requested"
    approval_id: UUID
    tool: str


class ApprovalDecided(BotEvent):
    type: ClassVar[str] = "bot.approval.decided"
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

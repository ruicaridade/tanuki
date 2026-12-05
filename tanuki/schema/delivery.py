from enum import StrEnum

from tanuki.schema.base import Schema


class DeliveryReason(StrEnum):
    MENTION = "mention"
    DIRECT = "direct"
    THREAD = "thread"


class DeliveryStatus(StrEnum):
    PENDING = "pending"
    RUNNING = "running"
    ANSWERED = "answered"
    SILENT = "silent"
    FAILED = "failed"


class EventReply(Schema):
    text: str
    silent: bool


class EventSilence(Schema):
    silent: bool

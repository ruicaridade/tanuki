from datetime import datetime
from typing import ClassVar

from tanuki.schema.events.base import Event


class TanukiStarted(Event):
    type: ClassVar[str] = "tanuki.started"

    version: str


class ScheduleFired(Event):
    type: ClassVar[str] = "schedule.fired"

    name: str
    at: datetime

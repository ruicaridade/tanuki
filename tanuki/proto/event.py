from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.schema.slack import SlackEventCallback


class EventIntakeProtocol(Protocol):
    @abstractmethod
    async def record_slack_event(self, callback: SlackEventCallback) -> None: ...


class DeliveryRunProtocol(Protocol):
    @abstractmethod
    async def claim_delivery(self) -> UUID | None: ...

    @abstractmethod
    async def run_delivery(self, delivery_id: UUID) -> None: ...

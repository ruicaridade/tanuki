from abc import abstractmethod
from typing import Protocol

from tanuki.plugins.automation.outcomes.schema import (
    ObservationCreate,
    ObservationDetail,
    OutcomeCreate,
    OutcomeDetail,
    OutcomeSearch,
)
from tanuki.tools.base import ToolContext


class OutcomeProtocol(Protocol):
    @abstractmethod
    async def track(self, context: ToolContext, draft: OutcomeCreate) -> OutcomeDetail: ...
    @abstractmethod
    async def record(self, context: ToolContext, draft: ObservationCreate) -> ObservationDetail: ...
    @abstractmethod
    async def search(self, context: ToolContext, query: OutcomeSearch) -> list[OutcomeDetail]: ...

from abc import abstractmethod
from typing import Protocol

from tanuki.schema.health import HealthReport


class HealthProbeProtocol(Protocol):
    @abstractmethod
    async def check_liveness(self) -> HealthReport: ...

    @abstractmethod
    async def check_readiness(self) -> HealthReport: ...

    @abstractmethod
    async def check_startup(self) -> HealthReport: ...

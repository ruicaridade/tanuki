from abc import abstractmethod
from typing import Protocol


class SkillStoreProtocol(Protocol):
    @abstractmethod
    async def publish(self) -> None: ...

    @abstractmethod
    def locations(self) -> list[str]: ...

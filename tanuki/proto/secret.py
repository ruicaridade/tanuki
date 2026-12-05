from abc import abstractmethod
from datetime import timedelta
from typing import Protocol


class SecretSealProtocol(Protocol):
    @abstractmethod
    def available(self) -> bool: ...

    @abstractmethod
    def seal(self, value: str) -> str: ...

    @abstractmethod
    def open(self, sealed: str, max_age: timedelta | None = None) -> str: ...

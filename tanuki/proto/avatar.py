from abc import abstractmethod
from typing import Protocol

from tanuki.schema.avatar import BotAvatar


class AvatarRenderProtocol(Protocol):
    @abstractmethod
    async def render(self, avatar: BotAvatar, size: int) -> bytes: ...

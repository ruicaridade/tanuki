from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from pydantic import SecretStr

from tanuki.models.bot import Bot
from tanuki.plugins.integrations.github.schema import (
    GithubAppSetupDetail,
    GithubCommitChanges,
    GithubCommitOid,
)


class GithubWriteProtocol(Protocol):
    @abstractmethod
    async def commit(self, changes: GithubCommitChanges) -> GithubCommitOid: ...

    @abstractmethod
    async def read_token(self) -> SecretStr: ...

    @abstractmethod
    async def write_token(self) -> SecretStr: ...

    @abstractmethod
    async def default_branch(self, repository: str) -> str: ...


class GithubSetupProtocol(Protocol):
    @abstractmethod
    async def manifest(self, bot: Bot, owner: str, personal: bool, user_id: UUID) -> GithubAppSetupDetail: ...

    @abstractmethod
    async def finish(self, state: str, code: str) -> str: ...

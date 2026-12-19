from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from pydantic import SecretStr

from tanuki.plugins.capabilities.skill_packages.events import PackageRefreshRequested
from tanuki.plugins.capabilities.skill_packages.schema import LibraryDetail, PackageCreate, SkillPatch


class PackageSourceProtocol(Protocol):
    @abstractmethod
    async def head(
        self, repository: str, token: str | None, releases_only: bool
    ) -> tuple[str, str | None]: ...

    @abstractmethod
    async def archive(self, repository: str, revision: str, token: str | None) -> bytes: ...


class PackageManagementProtocol(Protocol):
    @abstractmethod
    async def library(self) -> LibraryDetail: ...

    @abstractmethod
    async def install(self, draft: PackageCreate, user_id: UUID) -> None: ...

    @abstractmethod
    async def refresh(self, package_id: UUID, user_id: UUID, token: SecretStr | None) -> None: ...

    @abstractmethod
    async def refresh_all(self) -> None: ...

    @abstractmethod
    async def synchronize(self, event: PackageRefreshRequested, final_attempt: bool) -> None: ...

    @abstractmethod
    async def toggle(self, package_id: UUID, name: str, patch: SkillPatch, user_id: UUID) -> None: ...

    @abstractmethod
    async def remove(self, package_id: UUID, user_id: UUID) -> None: ...

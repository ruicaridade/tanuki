from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class PackageRefreshRequested(Event):
    type: ClassVar[str] = "skill_packages.refresh.requested"
    package_id: UUID
    user_id: UUID | None


class PackageRefreshed(Event):
    type: ClassVar[str] = "skill_packages.package.refreshed"
    package_id: UUID
    revision: str
    version: str | None


class PackageRefreshFailed(Event):
    type: ClassVar[str] = "skill_packages.refresh.failed"
    package_id: UUID


class PackageSkillUpdated(Event):
    type: ClassVar[str] = "skill_packages.skill.updated"
    package_id: UUID
    user_id: UUID
    name: str
    enabled: bool


class PackageRemoved(Event):
    type: ClassVar[str] = "skill_packages.package.removed"
    package_id: UUID
    user_id: UUID

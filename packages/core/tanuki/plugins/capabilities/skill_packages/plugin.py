from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import Annotated, ClassVar, override
from uuid import UUID

from aiohttp import ClientSession, ClientTimeout, DummyCookieJar
from fastapi import APIRouter, Depends, status
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.dependencies import AdminUser
from tanuki.lib.hooks import HookContext, Schedule, hook
from tanuki.lib.plugin import PluginTurn, SkillProvider
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.skill_workspace import SkillLibrary
from tanuki.lib.skills import skill_location
from tanuki.lib.state import CurrentRuntime, Database, EventSinkDep
from tanuki.models.bot import Bot
from tanuki.plugins.capabilities.skill_packages import queries
from tanuki.plugins.capabilities.skill_packages.events import (
    PackageRefreshed,
    PackageRefreshFailed,
    PackageRefreshRequested,
    PackageRemoved,
    PackageSkillUpdated,
)
from tanuki.plugins.capabilities.skill_packages.github import GithubSource
from tanuki.plugins.capabilities.skill_packages.proto import PackageManagementProtocol, PackageSourceProtocol
from tanuki.plugins.capabilities.skill_packages.schema import (
    LibraryDetail,
    PackageCreate,
    RefreshCreate,
    SkillPatch,
)
from tanuki.plugins.capabilities.skill_packages.service import PackageService
from tanuki.schema.events.base import Event
from tanuki.schema.events.tanuki import ScheduleFired
from tanuki.schema.skill import SkillGroup, SkillName, SkillSummary
from tanuki.tools.base import ToolContext

SYNC = "skill_packages.refresh"
router = APIRouter(tags=["system skills"])


async def get_source(runtime: CurrentRuntime) -> PackageSourceProtocol:
    client = runtime.plugin_registry.plugin(kind=SkillPackagesPlugin).client
    if client is None:
        raise PluginRegistrationError("Skill packages have not started")
    return GithubSource(client=client)


SourceDep = Annotated[PackageSourceProtocol, Depends(get_source)]


async def get_packages(
    db: Database, runtime: CurrentRuntime, events: EventSinkDep, source: SourceDep
) -> PackageManagementProtocol:
    return PackageService(
        db=db,
        events=events,
        secrets=SecretSeal(key=runtime.settings.secret_key),
        source=source,
        catalog=runtime.skills,
    )


PackagesDep = Annotated[PackageManagementProtocol, Depends(get_packages)]


@router.get("/packages")
async def library(user: AdminUser, packages: PackagesDep) -> LibraryDetail:
    return await packages.library()


@router.post("/packages", status_code=status.HTTP_202_ACCEPTED)
async def install(draft: PackageCreate, user: AdminUser, packages: PackagesDep, db: Database) -> None:
    await packages.install(draft=draft, user_id=user.id)
    await db.commit()


@router.post("/packages/{package_id}/refresh", status_code=status.HTTP_202_ACCEPTED)
async def refresh(
    package_id: UUID, draft: RefreshCreate, user: AdminUser, packages: PackagesDep, db: Database
) -> None:
    await packages.refresh(package_id=package_id, user_id=user.id, token=draft.token)
    await db.commit()


@router.patch("/packages/{package_id}/skills/{name}", status_code=status.HTTP_204_NO_CONTENT)
async def toggle(
    *,
    package_id: UUID,
    name: SkillName,
    patch: SkillPatch,
    user: AdminUser,
    packages: PackagesDep,
    db: Database,
) -> None:
    await packages.toggle(package_id=package_id, name=name, patch=patch, user_id=user.id)
    await db.commit()


@router.delete("/packages/{package_id}", status_code=status.HTTP_204_NO_CONTENT)
async def remove(package_id: UUID, user: AdminUser, packages: PackagesDep, db: Database) -> None:
    await packages.remove(package_id=package_id, user_id=user.id)
    await db.commit()


class SkillPackagesPlugin(SkillProvider):
    name: ClassVar[str] = "skill_packages"
    events: ClassVar[tuple[type[Event], ...]] = (
        PackageRefreshRequested,
        PackageRefreshed,
        PackageRefreshFailed,
        PackageSkillUpdated,
        PackageRemoved,
    )
    schedules: ClassVar[tuple[Schedule, ...]] = (Schedule(name=SYNC, cron="0 17 * * * *"),)
    client: ClientSession | None = None

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        async with ClientSession(timeout=ClientTimeout(total=30), cookie_jar=DummyCookieJar()) as client:
            self.client = client
            try:
                yield
            finally:
                self.client = None

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    def dashboard_router(self) -> APIRouter:
        shared = APIRouter(prefix=f"/{self.name}")
        shared.include_router(router)
        return shared

    @hook(ScheduleFired, name="refresh_packages", when=lambda event: event.name == SYNC)
    async def refresh_packages(
        self, event: ScheduleFired, context: HookContext, packages: PackagesDep
    ) -> None:
        await packages.refresh_all()

    @hook(PackageRefreshRequested, name="synchronize", partition=lambda event: str(event.package_id))
    async def synchronize(
        self, event: PackageRefreshRequested, context: HookContext, packages: PackagesDep
    ) -> None:
        await packages.synchronize(event=event, final_attempt=context.final_attempt)

    @override
    async def skill_groups(self, db: AsyncSession, bot: Bot) -> list[SkillGroup]:
        packages: dict[str, list[SkillSummary]] = {}
        for package, name, description in await queries.list_enabled_skills(db=db):
            packages.setdefault(package or "Installed skills", []).append(
                SkillSummary(name=name, description=description)
            )
        return [
            SkillGroup(plugin=self.name, title=title, skills=tuple(skills))
            for title, skills in packages.items()
        ]

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        files = await queries.list_enabled_files(db=db)
        library = (
            SkillLibrary(
                files={skill_location(name=name, path=path): content for name, path, content in files},
                identity=self.name,
            )
            if files
            else None
        )
        yield PluginTurn(skill_library=library)

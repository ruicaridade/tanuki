from typing import override
from uuid import UUID, uuid7

from pydantic import SecretStr
from sqlalchemy.exc import IntegrityError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.secret import SecretUnreadableError
from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.skills import GlobalSkills
from tanuki.plugins.capabilities.skill_packages import queries
from tanuki.plugins.capabilities.skill_packages.archive import read_package
from tanuki.plugins.capabilities.skill_packages.errors import (
    PackageConflictError,
    PackageImportError,
    PackageNotFoundError,
    PackageUnavailableError,
)
from tanuki.plugins.capabilities.skill_packages.events import (
    PackageRefreshed,
    PackageRefreshFailed,
    PackageRefreshRequested,
    PackageRemoved,
    PackageSkillUpdated,
)
from tanuki.plugins.capabilities.skill_packages.models import PackageFile, PackageSkill, SkillPackage
from tanuki.plugins.capabilities.skill_packages.proto import PackageManagementProtocol, PackageSourceProtocol
from tanuki.plugins.capabilities.skill_packages.schema import (
    ImportedPackage,
    LibraryDetail,
    PackageCreate,
    PackageDetail,
    SkillListItem,
    SkillPatch,
)


class PackageService(PackageManagementProtocol):
    def __init__(
        self,
        db: AsyncSession,
        events: EventSink,
        secrets: SecretSeal,
        source: PackageSourceProtocol,
        catalog: GlobalSkills,
    ) -> None:
        self.db = db
        self.events = events
        self.secrets = secrets
        self.source = source
        self.catalog = catalog

    @override
    async def library(self) -> LibraryDetail:
        packages = await queries.list_packages(db=self.db)
        return LibraryDetail(
            shared=sorted(
                skill.name for group in self.catalog.groups if group.plugin is None for skill in group.skills
            ),
            groups=self.catalog.groups,
            packages=[
                PackageDetail(
                    id=package.id,
                    repository=package.repository,
                    directory=package.directory,
                    releases_only=package.releases_only,
                    authenticated=package.credential is not None,
                    name=package.name,
                    version=package.version,
                    revision=package.revision,
                    refreshing=package.request_id is not None,
                    checked_at=package.checked_at,
                    error=package.error,
                    skipped=package.skipped,
                    skills=[
                        SkillListItem(name=skill.name, description=skill.description, enabled=skill.enabled)
                        for skill in package.skills
                    ],
                )
                for package in packages
            ],
        )

    async def _get(self, package_id: UUID) -> SkillPackage:
        package = await queries.find_package(db=self.db, package_id=package_id, lock=True)
        if package is None:
            raise PackageNotFoundError()
        return package

    @override
    async def install(self, draft: PackageCreate, user_id: UUID) -> None:
        credential = (
            self.secrets.seal(value=draft.token.get_secret_value()) if draft.token is not None else None
        )
        try:
            package = await queries.create_package(
                db=self.db,
                repository=draft.repository,
                directory=draft.directory,
                credential=credential,
                releases_only=draft.releases_only,
            )
        except IntegrityError as error:
            raise PackageConflictError() from error
        await self._request(package=package, user_id=user_id)

    async def _request(
        self, package: SkillPackage, user_id: UUID | None, token: SecretStr | None = None
    ) -> None:
        credential = (
            self.secrets.seal(value=token.get_secret_value()) if token is not None else package.credential
        )
        event = PackageRefreshRequested(package_id=package.id, user_id=user_id)
        await queries.update_request(db=self.db, package=package, request_id=event.id, credential=credential)
        await self.events.emit(event=event)

    @override
    async def refresh(self, package_id: UUID, user_id: UUID, token: SecretStr | None) -> None:
        await self._request(package=await self._get(package_id=package_id), user_id=user_id, token=token)

    @override
    async def refresh_all(self) -> None:
        for package_id in await queries.list_package_ids(db=self.db):
            package = await queries.find_package(db=self.db, package_id=package_id, lock=True)
            if package:
                await self._request(package=package, user_id=None)

    async def _download(self, package: SkillPackage) -> tuple[str, ImportedPackage | None]:
        try:
            token = self.secrets.open(sealed=package.credential) if package.credential is not None else None
        except SecretUnreadableError:
            raise PackageImportError(
                "The stored GitHub token could not be opened. Replace it and try again."
            ) from None

        revision, tag = await self.source.head(
            repository=package.repository, token=token, releases_only=package.releases_only
        )
        if revision in (package.revision, package.checked_revision) and (
            tag is None or tag == package.version
        ):
            return revision, None
        content = await self.source.archive(repository=package.repository, revision=revision, token=token)
        imported = await read_package(content=content, directory=package.directory)
        if package.name is not None and package.name != imported.name:
            raise PackageImportError("The plugin name has changed. Review the source before reinstalling.")
        if tag is not None:
            imported = imported.model_copy(update={"version": tag})
        if package.version is not None and imported.version == package.version:
            return revision, None
        if package.version is not None and imported.version is None:
            raise PackageImportError("This plugin no longer declares a version.")
        return revision, imported

    async def _replace(self, package: SkillPackage, imported: ImportedPackage, revision: str) -> None:
        enabled = {skill.name for skill in package.skills if skill.enabled}
        skills: list[PackageSkill] = []
        files: list[PackageFile] = []
        for item in imported.skills:
            identifier = uuid7()
            skills.append(
                PackageSkill(
                    id=identifier,
                    package_id=package.id,
                    name=item.name,
                    description=item.description,
                    enabled=item.name in enabled,
                )
            )
            files.extend(
                PackageFile(skill_id=identifier, path=path, content=data) for path, data in item.files.items()
            )

        await queries.delete_skills(db=self.db, package_id=package.id)
        await queries.create_skills(db=self.db, skills=skills, files=files)
        await queries.update_package(
            db=self.db,
            package=package,
            revision=revision,
            name=imported.name,
            version=imported.version,
            skipped=imported.skipped,
        )

    @override
    async def synchronize(self, event: PackageRefreshRequested, final_attempt: bool) -> None:
        package = await queries.find_package(db=self.db, package_id=event.package_id)
        if not package or package.request_id != event.id:
            return
        failure = None
        revision = None
        imported = None
        try:
            revision, imported = await self._download(package=package)
        except PackageImportError as error:
            if isinstance(error, PackageUnavailableError) and not final_attempt:
                raise
            failure = str(error)

        package = await queries.find_package(db=self.db, package_id=event.package_id, lock=True)
        if not package or package.request_id != event.id:
            return
        await queries.update_check(
            db=self.db, package=package, checked_at=utc_now(), error=failure, revision=revision
        )
        if revision is None:
            await self.events.emit(event=PackageRefreshFailed(package_id=package.id))
            return
        if imported:
            await self._replace(package=package, imported=imported, revision=revision)
        await self.events.emit(
            event=PackageRefreshed(
                package_id=package.id, revision=package.revision or revision, version=package.version
            )
        )

    @override
    async def toggle(self, package_id: UUID, name: str, patch: SkillPatch, user_id: UUID) -> None:
        package = await self._get(package_id=package_id)
        skill = next((item for item in package.skills if item.name == name), None)
        if not skill or patch.revision != package.revision:
            raise PackageConflictError(detail="The package changed. Refresh to review the latest skills.")
        if skill.enabled == patch.enabled:
            return
        if patch.enabled and name in self.catalog.names:
            raise PackageConflictError(detail="This name is reserved by a built-in skill or capability.")
        try:
            await queries.update_skill(db=self.db, skill=skill, enabled=patch.enabled)
        except IntegrityError as error:
            raise PackageConflictError(
                detail="Another package already provides this skill. Disable it there first."
            ) from error
        await self.events.emit(
            event=PackageSkillUpdated(
                package_id=package.id, name=name, user_id=user_id, enabled=patch.enabled
            )
        )

    @override
    async def remove(self, package_id: UUID, user_id: UUID) -> None:
        package = await self._get(package_id=package_id)
        await queries.delete_package(db=self.db, package=package)
        await self.events.emit(event=PackageRemoved(package_id=package_id, user_id=user_id))

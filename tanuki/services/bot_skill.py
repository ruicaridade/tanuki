import posixpath
from collections.abc import Sequence
from typing import override
from uuid import UUID

from pydantic_ai.workspaces import Workspace, WorkspaceBackend, WorkspaceError
from sqlalchemy.exc import NoResultFound
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.bot import BotNotFoundError, BuiltinBotError
from tanuki.errors.skill import (
    SkillFileConflictError,
    SkillFileNotFoundError,
    SkillFileRequiredError,
    SkillManifestDeleteError,
    SkillNameTakenError,
    SkillNotFoundError,
    SkillTooLargeError,
    SkillWorkspaceFileError,
)
from tanuki.lib.events import EventSink
from tanuki.lib.plugin import IntegrationPlugin, SkillProvider
from tanuki.lib.skill_workspace import SkillWorkspace
from tanuki.lib.skills import (
    SKILL_FILE,
    SKILL_FILE_LIMIT,
    GlobalSkills,
    check_skill_files,
    describe_skill,
    read_skill_archive,
    skill_location,
    validate_skill_path,
)
from tanuki.models.bot import Bot
from tanuki.models.skill import BotSkill, BotSkillFile
from tanuki.proto import BotSkillProtocol
from tanuki.queries import connection as connections
from tanuki.queries import lock as locks
from tanuki.queries import skill as skills
from tanuki.schema.events.bot import BotSkillDeleted, BotSkillUpdated
from tanuki.schema.skill import BotSkillFileExportDetail, SkillFileVersion, SkillGroup


class BotSkillService(BotSkillProtocol):
    def __init__(
        self, db: AsyncSession, events: EventSink, catalog: GlobalSkills, providers: Sequence[SkillProvider]
    ) -> None:
        self.db = db
        self.events = events
        self.catalog = catalog
        self.providers = providers
        self.reserved = catalog.names

    @override
    async def inherited(self, bot: Bot) -> list[SkillGroup]:
        connected = set(await connections.list_bot_plugins(db=self.db, bot_id=bot.id))
        groups = self.catalog.available(connected=connected)
        seen = {skill.name for group in groups for skill in group.skills}

        for provider in self.providers:
            if isinstance(provider, IntegrationPlugin) and provider.name not in connected:
                continue
            for group in await provider.skill_groups(db=self.db, bot=bot):
                available = tuple(skill for skill in group.skills if skill.name not in seen)
                if available:
                    groups.append(group.model_copy(update={"skills": available}))
                    seen.update(skill.name for skill in available)

        return groups

    @override
    async def list_skills(self, bot: Bot) -> list[BotSkill]:
        return list(await skills.list_skills(db=self.db, bot_id=bot.id))

    @override
    async def get_skill(self, bot: Bot, name: str) -> BotSkill:
        return await self._get(bot=bot, name=name)

    @override
    async def read_file(self, bot: Bot, name: str, path: str) -> BotSkillFile:
        validate_skill_path(path=path)
        skill = await self._get(bot=bot, name=name)

        try:
            return await skills.get_skill_file(db=self.db, skill_id=skill.id, path=path)
        except NoResultFound as error:
            raise SkillFileNotFoundError(name=name, path=path) from error

    @override
    async def write_file(
        self,
        bot: Bot,
        name: str,
        path: str,
        content: bytes,
        user_id: UUID | None,
        *,
        expected_version: SkillFileVersion | None = None,
    ) -> BotSkill:
        self._check_editable(bot=bot, name=name)
        validate_skill_path(path=path)
        manifest = path == SKILL_FILE
        description = await describe_skill(name=name, manifest=content) if manifest else None
        await self._lock(bot=bot)

        try:
            skill = await skills.get_skill(db=self.db, bot_id=bot.id, name=name)
        except NoResultFound as error:
            if expected_version is not None and expected_version != "new":
                raise SkillFileConflictError() from error

            if description is None:
                raise SkillFileRequiredError(name=name) from error

            check_skill_files(files={path: len(content)})
            skill = await skills.create_skill(
                db=self.db, bot_id=bot.id, name=name, description=description, updated_by=user_id
            )
            await skills.create_skill_file(db=self.db, skill_id=skill.id, path=path, content=content)
        else:
            file = next((item for item in skill.files if item.path == path), None)
            if expected_version is not None and expected_version != (file.updated_at if file else "new"):
                raise SkillFileConflictError()

            check_skill_files(files={file.path: file.size for file in skill.files} | {path: len(content)})

            if file is not None:
                await skills.update_skill_file(db=self.db, file=file, content=content)
            else:
                await skills.create_skill_file(db=self.db, skill_id=skill.id, path=path, content=content)

            await skills.update_skill(
                db=self.db,
                skill=skill,
                description=skill.description if description is None else description,
                updated_by=user_id,
            )

        await self.events.emit(
            event=BotSkillUpdated(bot_id=bot.id, skill=name, paths=[path], replaced=False, updated_by=user_id)
        )
        return await skills.get_skill(db=self.db, bot_id=bot.id, name=name)

    @override
    async def import_file(
        self,
        *,
        bot: Bot,
        name: str,
        path: str,
        workspace: WorkspaceBackend,
        source: str,
        user_id: UUID | None,
    ) -> BotSkill:
        facade = Workspace(workspace)
        contained = await _contained(workspace=facade, path=source)

        try:
            entry = await facade.stat(contained)

            if entry.is_dir:
                raise SkillWorkspaceFileError(path=source, reason="it's a folder")

            if entry.size is not None and entry.size > SKILL_FILE_LIMIT:
                raise SkillTooLargeError(reason=f"{source!r} is larger than {SKILL_FILE_LIMIT} bytes")

            content = await facade.read_bytes(contained)
        except (FileNotFoundError, NotADirectoryError) as error:
            raise SkillWorkspaceFileError(path=source, reason="it doesn't exist") from error
        except (WorkspaceError, PermissionError) as error:
            raise SkillWorkspaceFileError(path=source, reason=str(error) or type(error).__name__) from error

        return await self.write_file(bot=bot, name=name, path=path, content=content, user_id=user_id)

    @override
    async def export_file(
        self, *, bot: Bot, name: str, path: str, workspace: WorkspaceBackend, destination: str | None
    ) -> BotSkillFileExportDetail:
        file = await self.read_file(bot=bot, name=name, path=path)
        facade = Workspace(workspace)
        target = destination or posixpath.basename(path)
        contained = await _contained(workspace=facade, path=target)

        try:
            await facade.write_bytes(contained, file.content)
        except (WorkspaceError, OSError) as error:
            raise SkillWorkspaceFileError(path=target, reason=str(error) or type(error).__name__) from error

        return BotSkillFileExportDetail(skill=name, path=path, destination=contained, size=file.size)

    @override
    async def delete_file(self, bot: Bot, name: str, path: str, user_id: UUID | None) -> BotSkill:
        validate_skill_path(path=path)

        if path == SKILL_FILE:
            raise SkillManifestDeleteError(name=name)

        _check_custom(bot=bot)
        await self._lock(bot=bot)
        skill = await self._get(bot=bot, name=name)

        file = next((item for item in skill.files if item.path == path), None)
        if file is None:
            raise SkillFileNotFoundError(name=name, path=path)

        await skills.delete_skill_file(db=self.db, file=file)
        await skills.update_skill(db=self.db, skill=skill, description=skill.description, updated_by=user_id)
        await self.events.emit(
            event=BotSkillUpdated(bot_id=bot.id, skill=name, paths=[path], replaced=False, updated_by=user_id)
        )
        return await skills.get_skill(db=self.db, bot_id=bot.id, name=name)

    @override
    async def replace_skill(self, bot: Bot, name: str, archive: bytes, user_id: UUID | None) -> BotSkill:
        self._check_editable(bot=bot, name=name)
        files = read_skill_archive(archive=archive)

        if SKILL_FILE not in files:
            raise SkillFileRequiredError(name=name)

        description = await describe_skill(name=name, manifest=files[SKILL_FILE])
        await self._lock(bot=bot)

        try:
            skill = await skills.get_skill(db=self.db, bot_id=bot.id, name=name)
        except NoResultFound:
            skill = await skills.create_skill(
                db=self.db, bot_id=bot.id, name=name, description=description, updated_by=user_id
            )
        else:
            await skills.delete_skill_files(db=self.db, skill_id=skill.id)
            await skills.update_skill(db=self.db, skill=skill, description=description, updated_by=user_id)

        for path, content in sorted(files.items()):
            await skills.create_skill_file(db=self.db, skill_id=skill.id, path=path, content=content)

        await self.events.emit(
            event=BotSkillUpdated(
                bot_id=bot.id, skill=name, paths=sorted(files), replaced=True, updated_by=user_id
            )
        )
        return await skills.get_skill(db=self.db, bot_id=bot.id, name=name)

    @override
    async def delete_skill(self, bot: Bot, name: str, user_id: UUID | None) -> None:
        _check_custom(bot=bot)
        await self._lock(bot=bot)
        skill = await self._get(bot=bot, name=name)
        await skills.delete_skill(db=self.db, skill=skill)
        await self.events.emit(event=BotSkillDeleted(bot_id=bot.id, skill=name, deleted_by=user_id))

    @override
    async def workspace(self, bot: Bot) -> WorkspaceBackend | None:
        found = [
            skill
            for skill in await skills.list_skills_with_content(db=self.db, bot_id=bot.id)
            if skill.name not in self.reserved
        ]

        if not found:
            return None

        return SkillWorkspace(
            files={
                skill_location(name=skill.name, path=file.path): file.content
                for skill in found
                for file in skill.files
            },
            identity=str(bot.id),
        )

    async def _get(self, bot: Bot, name: str) -> BotSkill:
        try:
            return await skills.get_skill(db=self.db, bot_id=bot.id, name=name)
        except NoResultFound as error:
            raise SkillNotFoundError(name=name) from error

    async def _lock(self, bot: Bot) -> None:
        if not await locks.create_bot_lock(db=self.db, bot_id=bot.id):
            raise BotNotFoundError(name=bot.name)

    def _check_editable(self, bot: Bot, name: str) -> None:
        _check_custom(bot=bot)

        if name in self.reserved:
            raise SkillNameTakenError(name=name)


def _check_custom(bot: Bot) -> None:
    if bot.builtin:
        raise BuiltinBotError(name=bot.name)


async def _contained(workspace: Workspace, path: str) -> str:
    paths = workspace.paths
    parts = path.replace(paths.sep, "/").split("/")

    if "\0" in path:
        raise SkillWorkspaceFileError(path=path, reason="it contains a NUL character")

    if paths.isabs(path) or paths.splitdrive(path)[0] or ".." in parts:
        raise SkillWorkspaceFileError(path=path, reason="it must be inside your workspace, without '..'")

    try:
        root = paths.normcase(await workspace.realpath(path=await workspace.working_dir()))
        target = await workspace.realpath(path=await workspace.resolve(path))
    except (WorkspaceError, OSError) as error:
        raise SkillWorkspaceFileError(path=path, reason=str(error) or type(error).__name__) from error

    if not paths.normcase(target).startswith(root.rstrip(paths.sep) + paths.sep):
        raise SkillWorkspaceFileError(path=path, reason="it leads outside your workspace")

    return target

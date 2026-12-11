import posixpath
from typing import override
from uuid import UUID

from pydantic_ai.workspaces import Workspace, WorkspaceBackend, WorkspaceError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.skill import (
    SkillFileNotFoundError,
    SkillFileRequiredError,
    SkillManifestDeleteError,
    SkillNameTakenError,
    SkillNotFoundError,
    SkillTooLargeError,
    SkillWorkspaceFileError,
)
from tanuki.lib.skill_workspace import SkillWorkspace
from tanuki.lib.skills import (
    SKILL_FILE,
    SKILL_FILE_LIMIT,
    check_skill_files,
    describe_skill,
    read_skill_archive,
    skill_location,
    validate_skill_path,
)
from tanuki.models.bot import Bot
from tanuki.models.skill import BotSkill, BotSkillFile
from tanuki.proto import BotSkillProtocol
from tanuki.queries import skill as skills
from tanuki.schema.events.bot import BotSkillDeleted, BotSkillUpdated
from tanuki.schema.skill import BotSkillFileExportDetail
from tanuki.services.events import EventSink


class BotSkillService(BotSkillProtocol):
    def __init__(self, db: AsyncSession, events: EventSink, reserved: frozenset[str]) -> None:
        self.db = db
        self.events = events
        self.reserved = reserved

    @override
    async def list_skills(self, bot: Bot) -> list[BotSkill]:
        return list(await skills.list_skills(db=self.db, bot_id=bot.id))

    @override
    async def read_file(self, bot: Bot, name: str, path: str) -> BotSkillFile:
        skill = await self._get(bot=bot, name=name)

        if not await skills.exists_skill_file(db=self.db, skill_id=skill.id, path=path):
            raise SkillFileNotFoundError(name=name, path=path)

        return await skills.get_skill_file(db=self.db, skill_id=skill.id, path=path)

    @override
    async def write_file(
        self, bot: Bot, name: str, path: str, content: bytes, user_id: UUID | None
    ) -> BotSkill:
        self._check_name(name=name)
        validate_skill_path(path=path)
        manifest = path == SKILL_FILE
        description = await describe_skill(name=name, manifest=content) if manifest else None

        if not await skills.exists_skill(db=self.db, bot_id=bot.id, name=name):
            if description is None:
                raise SkillFileRequiredError(name=name)

            check_skill_files(files={path: len(content)})
            skill = await skills.create_skill(
                db=self.db, bot_id=bot.id, name=name, description=description, updated_by=user_id
            )
            await skills.create_skill_file(db=self.db, skill_id=skill.id, path=path, content=content)
        else:
            skill = await skills.get_skill(db=self.db, bot_id=bot.id, name=name)
            check_skill_files(files={file.path: file.size for file in skill.files} | {path: len(content)})

            if await skills.exists_skill_file(db=self.db, skill_id=skill.id, path=path):
                file = await skills.get_skill_file(db=self.db, skill_id=skill.id, path=path)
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

        try:
            entry = await facade.stat(source)

            if entry.is_dir:
                raise SkillWorkspaceFileError(path=source, reason="it's a folder")

            if entry.size is not None and entry.size > SKILL_FILE_LIMIT:
                raise SkillTooLargeError(reason=f"{source!r} is larger than {SKILL_FILE_LIMIT} bytes")

            content = await facade.read_bytes(source)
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

        try:
            await facade.write_bytes(target, file.content)
            resolved = await facade.resolve(target)
        except (WorkspaceError, OSError) as error:
            raise SkillWorkspaceFileError(path=target, reason=str(error) or type(error).__name__) from error

        return BotSkillFileExportDetail(skill=name, path=path, destination=resolved, size=file.size)

    @override
    async def delete_file(self, bot: Bot, name: str, path: str, user_id: UUID | None) -> BotSkill:
        if path == SKILL_FILE:
            raise SkillManifestDeleteError(name=name)

        skill = await self._get(bot=bot, name=name)

        if not await skills.exists_skill_file(db=self.db, skill_id=skill.id, path=path):
            raise SkillFileNotFoundError(name=name, path=path)

        file = await skills.get_skill_file(db=self.db, skill_id=skill.id, path=path)
        await skills.delete_skill_file(db=self.db, file=file)
        await skills.update_skill(db=self.db, skill=skill, description=skill.description, updated_by=user_id)
        await self.events.emit(
            event=BotSkillUpdated(bot_id=bot.id, skill=name, paths=[path], replaced=False, updated_by=user_id)
        )
        return await skills.get_skill(db=self.db, bot_id=bot.id, name=name)

    @override
    async def replace_skill(self, bot: Bot, name: str, archive: bytes, user_id: UUID | None) -> BotSkill:
        self._check_name(name=name)
        files = read_skill_archive(archive=archive)

        if SKILL_FILE not in files:
            raise SkillFileRequiredError(name=name)

        description = await describe_skill(name=name, manifest=files[SKILL_FILE])

        if await skills.exists_skill(db=self.db, bot_id=bot.id, name=name):
            skill = await skills.get_skill(db=self.db, bot_id=bot.id, name=name)
            await skills.delete_skill_files(db=self.db, skill_id=skill.id)
            await skills.update_skill(db=self.db, skill=skill, description=description, updated_by=user_id)
        else:
            skill = await skills.create_skill(
                db=self.db, bot_id=bot.id, name=name, description=description, updated_by=user_id
            )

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
        if not await skills.exists_skill(db=self.db, bot_id=bot.id, name=name):
            raise SkillNotFoundError(name=name)

        return await skills.get_skill(db=self.db, bot_id=bot.id, name=name)

    def _check_name(self, name: str) -> None:
        if name in self.reserved:
            raise SkillNameTakenError(name=name)

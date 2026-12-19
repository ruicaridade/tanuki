from tanuki.errors.skill import SkillFileBinaryError, SkillWorkspaceError
from tanuki.proto import BotSkillProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.skill import (
    BotSkillDelete,
    BotSkillDetail,
    BotSkillFileDelete,
    BotSkillFileDetail,
    BotSkillFileExport,
    BotSkillFileExportDetail,
    BotSkillFileImport,
    BotSkillFileRead,
    BotSkillFileWrite,
    BotSkillListItem,
)
from tanuki.tools.base import Tool, ToolContext, tool


class SkillTool(Tool):
    external_write = False

    def __init__(self, skills: BotSkillProtocol) -> None:
        self.skills = skills

    @tool(
        "List the skills people have written for you, with each one's files. Skills every bot has "
        "aren't listed.",
        level=BotAccessLevel.EDIT,
    )
    async def list_my_skills(self, context: ToolContext) -> list[BotSkillListItem]:
        found = await self.skills.list_skills(bot=context.bot)
        return [BotSkillListItem.model_validate(skill) for skill in found]

    @tool("Show a text file from one of your own skills, to review or change it.", level=BotAccessLevel.EDIT)
    async def open_skill_file(self, context: ToolContext, request: BotSkillFileRead) -> BotSkillFileDetail:
        file = await self.skills.read_file(bot=context.bot, name=request.skill, path=request.path)

        try:
            text = file.content.decode()
        except UnicodeDecodeError as error:
            raise SkillFileBinaryError(name=request.skill, path=request.path) from error

        return BotSkillFileDetail(skill=request.skill, path=request.path, size=file.size, text=text)

    @tool(
        "Write a text file in one of your own skills when someone asks you to learn or change how you do "
        "something. A new skill starts with its SKILL.md. Writing a file replaces it, and changes reach "
        "your skills from your next turn.",
        level=BotAccessLevel.EDIT,
    )
    async def write_skill_file(self, context: ToolContext, request: BotSkillFileWrite) -> BotSkillDetail:
        skill = await self.skills.write_file(
            bot=context.bot,
            name=request.skill,
            path=request.path,
            content=request.text.encode(),
            user_id=context.initiator_user_id,
        )
        return BotSkillDetail.model_validate(skill)

    @tool(
        "Copy a file from your workspace into one of your own skills, such as a template someone "
        "attached, so it becomes one of the skill's reference files.",
        level=BotAccessLevel.EDIT,
        requires_workspace=True,
    )
    async def copy_file_to_skill(self, context: ToolContext, request: BotSkillFileImport) -> BotSkillDetail:
        if context.workspace is None:
            raise SkillWorkspaceError

        skill = await self.skills.import_file(
            bot=context.bot,
            name=request.skill,
            path=request.path,
            workspace=context.workspace,
            source=request.source,
            user_id=context.initiator_user_id,
        )
        return BotSkillDetail.model_validate(skill)

    @tool(
        "Copy a file from one of your own skills into your workspace, such as a .docx template, to "
        "work on a copy with your shell and file tools.",
        requires_workspace=True,
    )
    async def copy_skill_file_to_workspace(
        self, context: ToolContext, request: BotSkillFileExport
    ) -> BotSkillFileExportDetail:
        if context.workspace is None:
            raise SkillWorkspaceError

        return await self.skills.export_file(
            bot=context.bot,
            name=request.skill,
            path=request.path,
            workspace=context.workspace,
            destination=request.destination,
        )

    @tool("Delete a reference file from one of your own skills.", level=BotAccessLevel.EDIT)
    async def delete_skill_file(self, context: ToolContext, request: BotSkillFileDelete) -> BotSkillDetail:
        skill = await self.skills.delete_file(
            bot=context.bot, name=request.skill, path=request.path, user_id=context.initiator_user_id
        )
        return BotSkillDetail.model_validate(skill)

    @tool("Delete one of your own skills with all its files.", level=BotAccessLevel.EDIT)
    async def delete_skill(self, context: ToolContext, request: BotSkillDelete) -> list[BotSkillListItem]:
        await self.skills.delete_skill(bot=context.bot, name=request.skill, user_id=context.initiator_user_id)
        found = await self.skills.list_skills(bot=context.bot)
        return [BotSkillListItem.model_validate(skill) for skill in found]

from typing import ClassVar

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.plugins.automation.maintenance.reports import Reports
from tanuki.plugins.automation.maintenance.schema import RepairHistory, RepairLookup
from tanuki.plugins.automation.workflows.tools import find_author
from tanuki.schema.access import BotAccessLevel
from tanuki.tools.base import Tool, ToolContext, tool


class MaintenanceTool(Tool):
    plugin: ClassVar[str] = "maintenance"
    external_write = False

    def __init__(self, db: AsyncSession, reports: Reports) -> None:
        self.db = db
        self.reports = reports

    @tool(
        "Read this bot's recent workflow repair outcomes, optionally for one workflow. "
        "Only use them as historical evidence. Applied changes still need confirmation.",
        level=BotAccessLevel.EDIT,
    )
    async def read_workflow_repairs(self, context: ToolContext, lookup: RepairLookup) -> RepairHistory:
        return await self.reports.history(
            bot=context.bot,
            user=await find_author(db=self.db, context=context),
            visibility=context.memory_actor_id,
            workflow_id=lookup.workflow_id,
        )

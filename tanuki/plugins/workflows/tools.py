from typing import ClassVar

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.user import User
from tanuki.plugins.workflows.errors import InvalidWorkflowError
from tanuki.plugins.workflows.proto import WorkflowProtocol
from tanuki.plugins.workflows.schema import (
    WorkflowActivation,
    WorkflowAuthoringDetail,
    WorkflowDetail,
    WorkflowPlan,
)
from tanuki.queries.user import find_user
from tanuki.schema.access import BotAccessLevel
from tanuki.tools.base import Tool, ToolContext, tool


class WorkflowTool(Tool):
    plugin: ClassVar[str] = "workflows"
    external_write = False

    def __init__(self, db: AsyncSession, workflows: WorkflowProtocol) -> None:
        self.db = db
        self.workflows = workflows

    async def _author(self, context: ToolContext) -> User:
        identifier = context.speaker_user_id
        user = await find_user(db=self.db, user_id=identifier) if identifier else None
        if user is None:
            raise InvalidWorkflowError(detail="Ask one signed-in editor to make the workflow request.")
        return user

    @tool(
        "Discover workflow triggers and filters, editable agents, this bot's connections, delivery "
        "targets and sandbox options. Registered integrations may still need a connection.",
        level=BotAccessLevel.EDIT,
    )
    async def workflow_capabilities(self, context: ToolContext) -> WorkflowAuthoringDetail:
        return await self.workflows.authoring(bot=context.bot, user=await self._author(context=context))

    @tool(
        "Create a multi-step workflow for this bot. Load build-workflows and check workflow_capabilities "
        "first. Include one trigger step. Save a draft by "
        "default. Set activate=true only on an explicit request to enable it. Returns the saved workflow.",
        level=BotAccessLevel.EDIT,
    )
    async def create_workflow(self, context: ToolContext, plan: WorkflowPlan) -> WorkflowDetail:
        return await self.workflows.create_for_bot(
            bot=context.bot, user=await self._author(context=context), plan=plan
        )

    @tool(
        "Activate a saved draft you created for this user, only when they ask to enable it. "
        "Use the draft subscription ID. The returned active subscription has a new ID.",
        level=BotAccessLevel.EDIT,
    )
    async def activate_workflow(self, context: ToolContext, target: WorkflowActivation) -> WorkflowDetail:
        return await self.workflows.activate_for_bot(
            bot=context.bot, user=await self._author(context=context), draft_id=target.draft_id
        )

from typing import ClassVar, override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.user import User
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.library import WorkflowLibrary
from tanuki.plugins.automation.workflows.schema import (
    EventMessageCreate,
    ScheduledMessageCreate,
    SimulationCreate,
    SimulationDetail,
    StateDetail,
    StateKey,
    StateUpdate,
    WorkflowActivation,
    WorkflowAuthoringDetail,
    WorkflowDetail,
    WorkflowPlan,
)
from tanuki.plugins.automation.workflows.service import WorkflowService
from tanuki.plugins.automation.workflows.simulation import simulate
from tanuki.plugins.automation.workflows.state import WorkflowStates
from tanuki.queries.user import find_user
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.workflow import TimedTrigger
from tanuki.tools.base import Tool, ToolContext, ToolSpec, tool

ACTIVATION = (
    "Set activate=true when the user clearly asks to receive a private dashboard alert or reminder. "
    "That request authorizes activation after verification. Require explicit permission for external "
    "delivery or other actions. For a requested draft set activate=false. For previews or explanations "
    "do not save. Ask before saving if the trigger, audience or intent to go live is unclear."
)


async def find_author(db: AsyncSession, context: ToolContext) -> User:
    identifier = context.speaker_user_id
    user = await find_user(db=db, user_id=identifier) if identifier else None
    if user is None:
        raise InvalidWorkflowError(detail="Ask one signed-in editor to make the workflow request.")
    return user


class WorkflowTool(Tool):
    plugin: ClassVar[str] = "workflows"
    external_write = False

    def __init__(
        self,
        db: AsyncSession,
        library: WorkflowLibrary,
        workflows: WorkflowService,
        timer: type[TimedTrigger] | None,
    ) -> None:
        self.db = db
        self.library = library
        self.workflows = workflows
        self.timer = timer

    @override
    def available(self, context: ToolContext) -> list[ToolSpec]:
        return [
            spec
            for spec in super().available(context=context)
            if self.timer is not None or spec.name != "schedule_message"
        ]

    @tool(
        "Discover workflow triggers and filters, editable agents, this bot's connections, delivery "
        "targets and sandbox options. Registered integrations may still need a connection.",
        level=BotAccessLevel.EDIT,
    )
    async def workflow_capabilities(self, context: ToolContext) -> WorkflowAuthoringDetail:
        return await self.library.authoring(
            bot=context.bot, user=await find_author(db=self.db, context=context)
        )

    @tool(
        "Dry-run a graph with hypothetical step results, blocked steps and expected output IDs. "
        "Trace routes without executing agents, code or delivery. Test quiet, alert and failure cases.",
        level=BotAccessLevel.EDIT,
    )
    async def simulate_workflow(self, request: SimulationCreate) -> SimulationDetail:
        return simulate(request=request)

    @tool(
        "Schedule a fixed message without a model turn. For dashboard notifications omit plugin and target. "
        "For Slack set plugin=slack and target to the channel ID. Check workflow_capabilities first. "
        "Set run_at to one ISO timestamp with offset or use cron and timezone for recurring delivery. "
        + ACTIVATION,
        level=BotAccessLevel.EDIT,
    )
    async def schedule_message(self, context: ToolContext, draft: ScheduledMessageCreate) -> WorkflowDetail:
        if self.timer is None:
            raise InvalidWorkflowError(detail="Enable schedules before scheduling a message.")
        return await self.workflows.create_for_bot(
            bot=context.bot,
            user=await find_author(db=self.db, context=context),
            plan=draft.plan(event_type=self.timer.type),
        )

    @tool(
        "Send a message on a plugin event, including conditional alerts. Prefer this over a manual graph. "
        "For logic beyond exact filters, supply decision with instruction describing when to send, "
        "and examples with input (synthetic event string) and send (boolean). Cover both outcomes. "
        "This automatically builds, simulates and tests an isolated decision agent before activation. "
        "verification_pending means verification is underway. Use for non-conversational "
        "triggers with scope in workflow_capabilities. Set event_type and filter.conditions. "
        "For the dashboard omit plugin and target. For external delivery set both. "
        "Preserve exact user wording without appending placeholders or details. "
        "Simulates before saving. " + ACTIVATION,
        level=BotAccessLevel.EDIT,
    )
    async def notify_on_event(self, context: ToolContext, draft: EventMessageCreate) -> WorkflowDetail:
        return await self.workflows.create_for_bot(
            bot=context.bot,
            user=await find_author(db=self.db, context=context),
            plan=draft.plan(bot_id=context.bot.id),
        )

    @tool(
        "Schedule fixed messages and dashboard notifications, or create a multi-step workflow. "
        "A schedules.trigger.fired workflow includes its own timer. Never add another schedule. "
        "Load build-workflows and check workflow_capabilities "
        "first. Include one trigger. For event decisions supply agent examples with synthetic input strings "
        "and exact expected labels for both branches. These agents run without tools. "
        "verification_pending means activation awaits model checks. "
        "For fixed messages put text on the trigger and connect directly to an output. " + ACTIVATION,
        level=BotAccessLevel.EDIT,
    )
    async def create_workflow(self, context: ToolContext, plan: WorkflowPlan) -> WorkflowDetail:
        return await self.workflows.create_for_bot(
            bot=context.bot, user=await find_author(db=self.db, context=context), plan=plan
        )

    @tool(
        "Activate a saved draft you created for this user, only when they ask to enable it. "
        "Use the draft subscription ID. The returned active subscription has a new ID.",
        level=BotAccessLevel.EDIT,
    )
    async def activate_workflow(self, context: ToolContext, target: WorkflowActivation) -> WorkflowDetail:
        return await self.workflows.activate_for_bot(
            bot=context.bot, user=await find_author(db=self.db, context=context), draft_id=target.draft_id
        )


class StateTool(Tool):
    plugin: ClassVar[str] = "workflows"
    external_write = False

    def __init__(self, states: WorkflowStates, workflow_id: UUID) -> None:
        self.states = states
        self.workflow_id = workflow_id

    @tool("Read one durable entry for this bot in this workflow. Missing entries have revision zero.")
    async def read_workflow_state(self, context: ToolContext, key: StateKey) -> StateDetail:
        return await self.states.read(workflow_id=self.workflow_id, bot_id=context.bot.id, name=key.name)

    @tool(
        "Save a checkpoint or receipt using the last read revision. On conflict reconcile the "
        "returned value before retrying. Never store credentials."
    )
    async def write_workflow_state(self, context: ToolContext, change: StateUpdate) -> StateDetail:
        return await self.states.write(workflow_id=self.workflow_id, bot_id=context.bot.id, change=change)

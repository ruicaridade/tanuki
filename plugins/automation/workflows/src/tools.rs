use tanuki::prelude::*;
use tanuki::queries::user as users;

use crate::errors::WorkflowError;
use crate::library::WorkflowLibrary;
use crate::schema::{
    EventMessageCreate, ScheduledMessageCreate, SimulationCreate, SimulationDetail, StateDetail, StateKey,
    StateUpdate, WorkflowActivation, WorkflowAuthoringDetail, WorkflowDetail, WorkflowPlan,
};
use crate::service::WorkflowService;
use crate::simulation::simulate;
use crate::state::WorkflowStates;

pub async fn find_author(context: &ToolContext) -> Result<User> {
    let author = match context.speaker_user_id() {
        Some(user_id) => users::find_user(context.events.db(), user_id).await?,
        None => None,
    };
    let reason = "Ask one signed-in editor to make the workflow request.";
    author.ok_or_else(|| WorkflowError::because(reason).into())
}

pub struct WorkflowTool {
    library: Dep<WorkflowLibrary>,
    workflows: Dep<WorkflowService>,
}

#[tools("workflows", external_write = false)]
impl WorkflowTool {
    pub fn new(library: Dep<WorkflowLibrary>, workflows: Dep<WorkflowService>) -> Self {
        Self { library, workflows }
    }

    #[tool(
        "Discover workflow triggers and filters, editable agents, this bot's connections, delivery \
        targets and sandbox options. Registered integrations may still need a connection.",
        level = Edit
    )]
    async fn workflow_capabilities(&self, context: &ToolContext) -> Result<WorkflowAuthoringDetail> {
        self.library.authoring(&context.bot, &find_author(context).await?).await
    }

    #[tool(
        "Dry-run a graph with hypothetical step results, blocked steps and expected output IDs. \
        Trace routes without executing agents, code or delivery. Test quiet, alert and failure cases.",
        level = Edit
    )]
    async fn simulate_workflow(&self, request: SimulationCreate) -> Result<SimulationDetail> {
        Ok(simulate(&request))
    }

    #[tool(
        "Send a message on a plugin event, including conditional alerts. Prefer this over a manual graph. \
        For logic beyond exact filters, supply decision with instruction describing when to send, \
        and examples with input (synthetic event string) and send (boolean). Cover both outcomes. \
        This automatically builds, simulates and tests an isolated decision agent before activation. \
        verification_pending means verification is underway. Use for non-conversational \
        triggers with scope in workflow_capabilities. Set event_type and filter.conditions. \
        For the dashboard omit plugin and target. For external delivery set both. \
        Preserve exact user wording without appending placeholders or details. \
        Simulates before saving. \
        Set activate=true when the user clearly asks to receive a private dashboard alert or reminder. \
        That request authorizes activation after verification. Require explicit permission for external \
        delivery or other actions. For a requested draft set activate=false. For previews or explanations \
        do not save. Ask before saving if the trigger, audience or intent to go live is unclear.",
        level = Edit
    )]
    async fn notify_on_event(
        &self,
        context: &ToolContext,
        draft: EventMessageCreate,
    ) -> Result<WorkflowDetail> {
        let author = find_author(context).await?;
        self.workflows.create_for_bot(&context.bot, &author, draft.plan(context.bot.id)?).await
    }

    #[tool(
        "Schedule fixed messages and dashboard notifications, or create a multi-step workflow. \
        A schedules.trigger.fired workflow includes its own timer. Never add another schedule. \
        Load build-workflows and check workflow_capabilities \
        first. Include one trigger. For event decisions supply agent examples with synthetic input strings \
        and exact expected labels for both branches. These agents run without tools. \
        verification_pending means activation awaits model checks. \
        For fixed messages put text on the trigger and connect directly to an output. \
        Set activate=true when the user clearly asks to receive a private dashboard alert or reminder. \
        That request authorizes activation after verification. Require explicit permission for external \
        delivery or other actions. For a requested draft set activate=false. For previews or explanations \
        do not save. Ask before saving if the trigger, audience or intent to go live is unclear.",
        level = Edit
    )]
    async fn create_workflow(&self, context: &ToolContext, plan: WorkflowPlan) -> Result<WorkflowDetail> {
        self.workflows.create_for_bot(&context.bot, &find_author(context).await?, plan).await
    }

    #[tool(
        "Activate a saved draft you created for this user, only when they ask to enable it. \
        Use the draft subscription ID. The returned active subscription has a new ID.",
        level = Edit
    )]
    async fn activate_workflow(
        &self,
        context: &ToolContext,
        target: WorkflowActivation,
    ) -> Result<WorkflowDetail> {
        let author = find_author(context).await?;
        self.workflows.activate_for_bot(&context.bot, &author, target.draft_id).await
    }
}

pub struct TimerTool {
    workflows: Dep<WorkflowService>,
    timer: &'static Kind,
}

#[tools("workflows", external_write = false)]
impl TimerTool {
    pub fn new(workflows: Dep<WorkflowService>, timer: &'static Kind) -> Self {
        Self { workflows, timer }
    }

    #[tool(
        "Schedule a fixed message without a model turn. For dashboard notifications omit plugin and target. \
        For external delivery set both, as workflow_capabilities describes for that plugin. \
        Set run_at to one ISO timestamp with offset or use cron and timezone for recurring delivery. \
        Set activate=true when the user clearly asks to receive a private dashboard alert or reminder. \
        That request authorizes activation after verification. Require explicit permission for external \
        delivery or other actions. For a requested draft set activate=false. For previews or explanations \
        do not save. Ask before saving if the trigger, audience or intent to go live is unclear.",
        level = Edit
    )]
    async fn schedule_message(
        &self,
        context: &ToolContext,
        draft: ScheduledMessageCreate,
    ) -> Result<WorkflowDetail> {
        let author = find_author(context).await?;
        self.workflows.create_for_bot(&context.bot, &author, draft.plan(self.timer)?).await
    }
}

pub struct StateTool {
    states: Dep<WorkflowStates>,
    workflow_id: Uuid,
}

#[tools("workflows", external_write = false)]
impl StateTool {
    pub fn new(states: Dep<WorkflowStates>, workflow_id: Uuid) -> Self {
        Self { states, workflow_id }
    }

    #[tool("Read one durable entry for this bot in this workflow. Missing entries have revision zero.")]
    async fn read_workflow_state(&self, context: &ToolContext, key: StateKey) -> Result<StateDetail> {
        self.states.read(self.workflow_id, context.bot.id, key.name).await
    }

    #[tool(
        "Save a checkpoint or receipt using the last read revision. On conflict reconcile the \
        returned value before retrying. Never store credentials."
    )]
    async fn write_workflow_state(&self, context: &ToolContext, change: StateUpdate) -> Result<StateDetail> {
        self.states.write(self.workflow_id, context.bot.id, change).await
    }
}

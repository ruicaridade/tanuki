use tanuki::memory::private_memory_actor;
use tanuki::prelude::*;
use tanuki::schema::workflow::{StepId, WorkflowResult, WorkflowStepRun};

#[schema]
pub enum BlockReason {
    AccessDenied,
    BotPaused,
    Expired,
    UndeclaredLabel,
    PrivateConversation,
    InputUnavailable,
    CodeUnavailable,
    Undeliverable,
}

impl BlockReason {
    pub fn explain(self) -> &'static str {
        match self {
            Self::AccessDenied => "the person who set it up no longer has the access it needs",
            Self::BotPaused => "a bot it uses is paused",
            Self::Expired => "the automation expired",
            Self::UndeclaredLabel => "its answer wasn't one of the allowed choices",
            Self::PrivateConversation => "it would have shared a private conversation with another bot",
            Self::InputUnavailable => "the results it needs are missing or too large",
            Self::CodeUnavailable => "its code couldn't run or wasn't allowed to",
            Self::Undeliverable => "its result couldn't be delivered",
        }
    }
}

#[event("workflows.workflow.saved", is(BotEvent), activity)]
pub struct WorkflowSaved {
    pub bot_id: Uuid,
    pub subscription_id: Uuid,
    #[serde(default)]
    pub draft: bool,
    pub user_id: Uuid,
}

#[event("workflows.review.requested", is(BotEvent), starts_workflows = false)]
pub struct WorkflowReviewRequested {
    pub bot_id: Uuid,
    pub workflow_id: Uuid,
    pub revision_id: Uuid,
    #[serde(default)]
    pub authoring_conversation: Option<String>,
}

#[event("workflows.draft.deleted", is(BotEvent), activity)]
pub struct DraftDeleted {
    pub bot_id: Uuid,
    pub draft_id: Uuid,
    pub user_id: Uuid,
}

#[event(
    "workflows.step.requested",
    is(BotEvent, Conversational),
    background,
    counts_as_hop = false,
    starts_workflows = false
)]
pub struct StepReady {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub workflow_id: Uuid,
    pub run_id: Uuid,
    pub step_id: StepId,
    pub result_ids: Vec<Option<Uuid>>,
    pub route: String,
    #[serde(default)]
    pub trigger_type: Option<String>,
    #[serde(default)]
    pub trigger_details: Option<String>,
}

impl StepReady {
    pub fn step(&self) -> WorkflowStepRun {
        WorkflowStepRun { workflow_id: self.workflow_id, run_id: self.run_id, step_id: self.step_id.clone() }
    }
}

impl Conversational for StepReady {
    fn conversation_key(&self) -> String {
        format!("step:{}", self.id)
    }

    fn actor_id(&self) -> String {
        self.conversation_key()
    }

    fn memory_actor_id(&self) -> String {
        private_memory_actor(&[&self.conversation_key()])
    }
}

#[schema]
pub enum ActionKind {
    Code,
    Output,
}

#[event("workflows.action.requested", starts_workflows = false)]
pub struct ActionRequested {
    pub step: WorkflowStepRun,
    pub kind: ActionKind,
    pub result_ids: Vec<Option<Uuid>>,
}

#[event("workflows.step.skipped", is(BotEvent), activity, starts_workflows = false)]
pub struct StepSkipped {
    pub bot_id: Uuid,
    pub step: WorkflowStepRun,
}

#[event("workflows.step.blocked", is(BotEvent), activity, starts_workflows = false)]
pub struct StepBlocked {
    pub bot_id: Uuid,
    pub step_id: StepId,
    pub workflow_id: Uuid,
    #[serde(default)]
    pub run_id: Option<Uuid>,
    #[serde(default)]
    pub reason: Option<BlockReason>,
}

#[event("workflows.step.completed", is(BotEvent), activity, starts_workflows = false)]
pub struct StepCompleted {
    pub bot_id: Uuid,
    pub result_id: Uuid,
    #[serde(default)]
    pub step: Option<WorkflowStepRun>,
    #[serde(default)]
    pub result: Option<WorkflowResult>,
}

#[event("workflows.notification.delivered", is(PersonalEvent, BotEvent), activity)]
pub struct NotificationDelivered {
    pub user_id: Uuid,
    pub bot_id: Uuid,
    pub workflow_id: Uuid,
    #[serde(default)]
    pub watchdog: bool,
    #[serde(default)]
    pub outage: bool,
    pub title: String,
    pub text: String,
}

#[event("workflows.state.updated", is(BotEvent))]
pub struct WorkflowStateUpdated {
    pub bot_id: Uuid,
    pub workflow_id: Uuid,
    pub name: String,
    pub revision: i32,
}

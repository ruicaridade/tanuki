mod graph;
mod message;
mod simulation;
mod state;

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::schema::conversation::Conversation;
use tanuki::schema::subscription::{
    EventTypeName, SubscriptionCreate, SubscriptionDetail, SubscriptionFilter, SubscriptionInstruction,
};
use tanuki::schema::workflow::WorkflowCodePolicy;
use tanuki::text;

pub use graph::*;
pub use message::*;
pub use simulation::*;
pub use state::*;

text!(pub WorkflowTitle(1..=90, trim));
text!(pub WorkflowDestinationName(1..=300, trim));

const POSITIONS: [i32; 6] = [0, 80, 400, 0, 800, 80];

#[schema]
pub enum TriggerScope {
    Personal,
    Bot,
    Workspace,
}

#[schema]
pub struct TriggerOption {
    pub event_type: String,
    pub plugin: String,
    pub fields: Vec<String>,
    #[serde(default)]
    pub scope: Option<TriggerScope>,
    #[serde(default)]
    pub boolean_fields: Vec<String>,
    pub reply: bool,
    #[serde(default)]
    pub reply_result: bool,
    pub requires_connection: bool,
    #[serde(default)]
    pub external_delivery: bool,
}

#[schema]
pub struct WorkflowActionOption {
    pub label: Option<String>,
    pub title_label: Option<String>,
    pub requires_connection: bool,
    pub returns_result: bool,
}

#[schema]
pub struct RunnerOption {
    pub language: Language,
    pub label: String,
    pub template: String,
}

#[schema]
pub struct WorkflowCapabilities {
    #[serde(default)]
    pub runners: Vec<RunnerOption>,
    #[serde(default)]
    pub triggers: Vec<TriggerOption>,
    #[serde(default)]
    pub workflow_code: Option<WorkflowCodePolicy>,
    #[serde(default)]
    pub maintenance: bool,
    #[serde(default)]
    pub actions: BTreeMap<String, WorkflowActionOption>,
    #[serde(default)]
    pub destinations: BTreeMap<String, String>,
}

#[schema]
pub struct WorkflowAgentOption {
    pub id: Uuid,
    pub name: String,
    pub access: BotAccessLevel,
}

#[schema]
pub struct WorkflowAuthoringDetail {
    #[serde(flatten)]
    pub capabilities: WorkflowCapabilities,
    pub primary_bot_id: Uuid,
    pub agents: Vec<WorkflowAgentOption>,
    pub connected_plugins: Vec<String>,
}

#[schema]
pub struct NotificationListItem {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub title: String,
    pub text: String,
}

#[schema]
pub struct WorkflowActivation {
    pub draft_id: Uuid,
}

#[schema]
pub struct WorkflowPlan {
    pub title: WorkflowTitle,
    pub event_type: EventTypeName,
    pub filter: SubscriptionFilter,
    #[garde(dive)]
    pub graph: WorkflowGraph,
    #[serde(default)]
    pub activate: bool,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
}

impl WorkflowPlan {
    pub fn workflow(self) -> WorkflowCreate {
        let subscription = SubscriptionCreate {
            event_type: self.event_type,
            filter: self.filter,
            instruction: self.graph.roots().next().map(|root| root.instruction.clone()),
            delivery: if self.graph.reply().is_some() { TurnDelivery::Origin } else { TurnDelivery::None },
            expires_at: self.expires_at,
        };

        WorkflowCreate {
            draft: !self.activate,
            ..WorkflowCreate::new(self.title, Some(self.graph.without_positions()), subscription)
        }
    }
}

#[schema]
pub struct WorkflowMetadata {
    #[serde(default)]
    #[garde(dive)]
    pub graph: Option<WorkflowGraph>,
    pub title: WorkflowTitle,
    #[serde(default = "default_positions")]
    #[garde(inner(range(min = -100_000, max = 100_000)))]
    #[schemars(inner(range(min = -100_000, max = 100_000)))]
    #[schema(minimum = -100_000, maximum = 100_000)]
    pub positions: [i32; 6],
    #[serde(default)]
    pub destination: Option<WorkflowDestinationName>,
}

fn default_positions() -> [i32; 6] {
    POSITIONS
}

#[schema]
#[serde(deny_unknown_fields)]
pub struct WorkflowCreate {
    #[serde(flatten)]
    #[garde(dive)]
    pub layout: WorkflowMetadata,
    #[serde(default)]
    pub draft: bool,
    #[garde(dive)]
    pub subscription: SubscriptionCreate,
    #[serde(default)]
    pub replaces: Option<Uuid>,
}

impl WorkflowCreate {
    pub fn new(title: WorkflowTitle, graph: Option<WorkflowGraph>, subscription: SubscriptionCreate) -> Self {
        let layout = WorkflowMetadata { graph, title, positions: POSITIONS, destination: None };
        Self { layout, draft: false, subscription, replaces: None }
    }

    pub fn graph(&self) -> Option<&WorkflowGraph> {
        self.layout.graph.as_ref()
    }
}

#[schema]
#[derive(Default)]
pub enum Maintenance {
    Automatic,
    #[default]
    Manual,
}

#[schema]
#[derive(Default)]
pub struct Upkeep {
    #[serde(default)]
    pub maintenance: Maintenance,
    #[serde(default)]
    pub maintenance_goal: Option<String>,
    #[serde(default)]
    pub revision_id: Option<Uuid>,
}

impl Upkeep {
    pub fn goal(&self) -> &str {
        self.maintenance_goal.as_deref().unwrap_or_default().trim()
    }
}

#[schema]
#[serde(deny_unknown_fields)]
pub struct WorkflowSave {
    #[serde(flatten)]
    #[garde(dive)]
    pub layout: WorkflowMetadata,
    #[serde(default)]
    pub draft: bool,
    #[garde(dive)]
    pub subscription: SubscriptionCreate,
    #[serde(default)]
    pub replaces: Option<Uuid>,
    #[serde(flatten)]
    pub upkeep: Upkeep,
}

impl WorkflowSave {
    pub fn split(self) -> (WorkflowCreate, Upkeep) {
        let Self { layout, draft, subscription, replaces, upkeep } = self;
        (WorkflowCreate { layout, draft, subscription, replaces }, upkeep)
    }
}

#[schema]
pub struct Automation {
    pub event_type: EventTypeName,
    pub filter: SubscriptionFilter,
    #[serde(default)]
    #[garde(dive)]
    pub graph: Option<WorkflowGraph>,
    #[serde(default)]
    pub instruction: Option<SubscriptionInstruction>,
}

impl Automation {
    pub fn of(plan: &WorkflowCreate) -> Self {
        let WorkflowCreate { layout, subscription, .. } = plan.clone();
        let instruction = subscription.instruction.filter(|_| layout.graph.is_none());

        Self {
            event_type: subscription.event_type,
            filter: subscription.filter,
            graph: layout.graph,
            instruction,
        }
    }

    pub fn replacing(self, plan: WorkflowCreate, workflow_id: Uuid) -> WorkflowCreate {
        let instruction = match &self.graph {
            Some(graph) => graph.roots().next().map(|root| root.instruction.clone()),
            None => self.instruction,
        };
        let subscription = SubscriptionCreate {
            event_type: self.event_type,
            filter: self.filter,
            instruction,
            ..plan.subscription
        };
        let layout = WorkflowMetadata { graph: self.graph, positions: POSITIONS, ..plan.layout };

        WorkflowCreate { layout, draft: false, subscription, replaces: Some(workflow_id) }
    }
}

#[schema]
pub struct RevisionDetail {
    pub revision_id: Uuid,
    pub workflow_id: Uuid,
    pub plan: WorkflowCreate,
}

#[schema]
pub struct SubscriptionDraft {
    #[serde(flatten)]
    pub subscription: SubscriptionDetail,
    #[serde(default)]
    pub home: Option<Conversation>,
}

#[schema]
pub struct WorkflowDetail {
    #[serde(default)]
    pub maintenance: Maintenance,
    #[serde(default)]
    pub maintenance_goal: Option<String>,
    #[serde(default)]
    pub revision_id: Option<Uuid>,
    #[serde(default)]
    pub verification_pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulation: Option<SimulationDetail>,
    #[serde(default)]
    pub draft: bool,
    pub bot_id: Uuid,
    pub subscription: SubscriptionDetail,
    pub layout: Option<WorkflowMetadata>,
}

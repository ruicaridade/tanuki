use std::collections::BTreeMap;

use chrono::{DateTime, FixedOffset, Utc};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use tanuki::clock::{iso_format, read_moment};
use tanuki::prelude::*;
use tanuki::schema::parse;
use tanuki::schema::subscription::{EventTypeName, SubscriptionCondition, SubscriptionInstruction};
use tanuki::schema::workflow::StepId;
use tanuki_schedules::schema::ScheduleTiming;
use tanuki_workflows::schema::{Automation, ConnectionCondition};
use utoipa::IntoParams;

pub const MAX_FIELDS: usize = 20;

const LITERAL_WORDING: &str = "True when the user specifies the message to deliver verbatim. False when \
    paraphrasing is allowed. Quoted trigger values and examples alone do not prescribe message text.";

pub type Fields = BTreeMap<String, Option<FieldValue>>;

#[schema]
#[derive(Eq)]
#[serde(untagged)]
pub enum FieldValue {
    Flag(bool),
    Integer(i64),
    Text(String),
}

impl From<FieldValue> for Value {
    fn from(value: FieldValue) -> Self {
        match value {
            FieldValue::Flag(flag) => flag.into(),
            FieldValue::Integer(number) => number.into(),
            FieldValue::Text(text) => text.into(),
        }
    }
}

pub fn trigger_fields(fields: &Fields) -> Vec<(String, Value)> {
    fields.iter().map(|(name, value)| (name.clone(), value.clone().into())).collect()
}

#[schema]
pub struct RepairStepPatch {
    pub id: StepId,
    #[serde(default)]
    pub text: Option<SubscriptionInstruction>,
    #[serde(default)]
    pub instruction: Option<SubscriptionInstruction>,
    #[serde(default)]
    pub inputs: Option<Vec<StepId>>,
    #[serde(default)]
    #[garde(dive)]
    pub input_conditions: Option<BTreeMap<StepId, ConnectionCondition>>,
}

#[schema]
pub struct AutomationPatch {
    #[serde(default)]
    pub event_type: Option<EventTypeName>,
    #[serde(default)]
    pub conditions: Option<Vec<SubscriptionCondition>>,
    #[serde(default)]
    pub instruction: Option<SubscriptionInstruction>,
    #[serde(default)]
    #[garde(length(max = 128), dive)]
    #[schemars(length(max = 128))]
    pub steps: Vec<RepairStepPatch>,
}

#[schema]
pub struct RepairProposal {
    #[serde(default)]
    #[garde(dive)]
    pub patch: Option<AutomationPatch>,
    pub reason: SubscriptionInstruction,
    #[serde(default)]
    #[garde(dive)]
    pub plan: Option<Automation>,
    #[serde(default)]
    pub step_id: Option<String>,
    #[serde(default)]
    pub instruction: Option<SubscriptionInstruction>,
    #[serde(default)]
    pub await_next_run: bool,
}

#[schema]
pub struct Scenario {
    #[serde(default)]
    pub exact: bool,
    #[serde(default)]
    pub decision_fields: Vec<String>,
    #[serde(default)]
    pub tool: Option<String>,
    #[serde(default)]
    pub fields: Fields,
    #[serde(default)]
    pub observation: Option<String>,
    pub outputs: Vec<SubscriptionInstruction>,
}

impl Scenario {
    pub fn same_input(&self, other: &Self) -> bool {
        self.fields == other.fields && self.tool == other.tool && self.observation == other.observation
    }

    pub fn contradicts(&self, other: &Self) -> bool {
        self.outputs.len() != other.outputs.len()
            || ((self.exact || other.exact) && self.outputs != other.outputs)
    }
}

#[schema]
pub struct Source {
    pub event_type: EventTypeName,
    #[serde(default)]
    pub cron: Option<String>,
    #[serde(default = "utc")]
    pub timezone: String,
    #[serde(default, deserialize_with = "read_moment")]
    pub run_at: Option<DateTime<FixedOffset>>,
}

fn utc() -> String {
    "UTC".to_owned()
}

impl Source {
    pub fn timing(&self) -> Result<ScheduleTiming> {
        let run_at = self.run_at.as_ref().map(iso_format);
        parse(json!({ "cron": self.cron, "run_at": run_at, "timezone": self.timezone }))
    }
}

#[schema]
#[serde(deny_unknown_fields)]
pub struct Expectations {
    #[serde(flatten)]
    pub source: Source,
    pub cases: Vec<Scenario>,
    #[serde(default)]
    pub condition: Option<SubscriptionCondition>,
}

impl Expectations {
    pub fn exact(&self) -> bool {
        self.cases.iter().any(|case| case.exact)
    }
}

#[schema]
pub struct EffectComparison {
    pub case: Scenario,
    pub actual: Vec<String>,
    #[serde(default)]
    pub index: usize,
}

#[schema]
pub struct EffectVerdict {
    pub matches: Option<bool>,
}

#[schema]
pub struct ExpectedEffect {
    #[schemars(description = LITERAL_WORDING)]
    pub exact: bool,
    #[serde(default)]
    #[garde(length(max = MAX_FIELDS))]
    #[schemars(length(max = MAX_FIELDS))]
    pub decision_fields: Vec<String>,
    #[garde(inner(length(max = 12)))]
    #[schemars(inner(length(max = 12)))]
    pub outputs: Option<Vec<SubscriptionInstruction>>,
}

#[schema]
pub struct AcceptanceField {
    pub name: String,
    pub value: Option<FieldValue>,
}

#[schema]
pub struct AcceptanceInput {
    #[serde(default)]
    pub tool: Option<String>,
    #[serde(default)]
    #[garde(length(max = MAX_FIELDS))]
    #[schemars(length(max = MAX_FIELDS))]
    pub fields: Vec<AcceptanceField>,
    #[serde(default)]
    pub observation: Option<String>,
    #[serde(default)]
    pub boundary: bool,
    #[garde(length(max = 12))]
    #[schemars(length(max = 12))]
    pub outputs: Vec<SubscriptionInstruction>,
}

#[schema]
pub enum AcceptanceRule {
    Unconditional,
    Filter,
    Conditional,
    Unclear,
}

#[schema]
#[serde(deny_unknown_fields)]
pub struct AcceptanceCases {
    #[schemars(description = LITERAL_WORDING)]
    pub exact: bool,
    pub rule: AcceptanceRule,
    #[serde(flatten)]
    pub source: Source,
    #[serde(default)]
    pub condition: Option<SubscriptionCondition>,
    #[garde(length(max = 5), dive)]
    #[schemars(length(max = 5))]
    pub cases: Vec<AcceptanceInput>,
}

#[schema]
pub struct RunEvidence {
    #[serde(default = "intact")]
    pub complete: bool,
    pub trigger: String,
    #[serde(default)]
    pub matched: Option<bool>,
    #[serde(default)]
    pub fields: Fields,
    #[serde(default)]
    pub steps: BTreeMap<String, String>,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub receipts: Vec<String>,
}

fn intact() -> bool {
    true
}

impl RunEvidence {
    pub fn missing(trigger: impl Into<String>) -> Self {
        Self {
            complete: true,
            trigger: trigger.into(),
            matched: None,
            fields: Fields::new(),
            steps: BTreeMap::new(),
            outputs: Vec::new(),
            receipts: Vec::new(),
        }
    }
}

#[schema]
pub struct RepairLookup {
    #[serde(default)]
    pub workflow_id: Option<Uuid>,
}

#[schema]
pub struct RepairRecord {
    pub workflow_id: Uuid,
    pub title: String,
    pub revision_id: Option<Uuid>,
    pub outcome: String,
    pub occurrence: String,
    pub failure: String,
    pub attempts: u32,
    pub history: Vec<String>,
}

#[schema]
pub struct RepairHistory {
    pub records: Vec<RepairRecord>,
}

#[schema]
pub struct RecoveryEntry {
    pub event_id: Uuid,
    pub event_type: String,
    pub occurred_at: DateTime<Utc>,
}

#[schema]
pub struct RecoveryDetail {
    #[serde(default)]
    pub failed_runs: u32,
    #[serde(default)]
    pub outage_notified: bool,
    pub workflow_id: Uuid,
    pub correlation_id: Uuid,
    pub status: String,
    pub attempts: u32,
    pub cost_usd: Decimal,
    pub events: Vec<RecoveryEntry>,
    #[serde(default)]
    pub missed: Vec<String>,
    #[serde(default)]
    #[garde(dive)]
    pub proposal: Option<Automation>,
    #[serde(default)]
    pub approval_id: Option<Uuid>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[schema]
#[derive(Default)]
pub enum HealthWindow {
    #[default]
    #[serde(rename = "7")]
    Week,
    #[serde(rename = "30")]
    Month,
}

impl HealthWindow {
    pub fn days(self) -> i64 {
        match self {
            Self::Week => 7,
            Self::Month => 30,
        }
    }
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HealthQuery {
    #[serde(default)]
    pub days: HealthWindow,
}

#[schema]
pub struct WorkflowHealthListItem {
    pub workflow_id: Uuid,
    pub last_activity: DateTime<Utc>,
    pub runs: i64,
    pub failures: i64,
    pub attempts: i64,
    pub applied: i64,
    pub approved: i64,
    pub verified: i64,
    pub notices: i64,
    pub audits: i64,
    pub matches: i64,
    pub mismatches: i64,
    #[serde(default)]
    pub verification_cost: Decimal,
    #[serde(default)]
    pub repair_cost: Decimal,
    #[serde(default)]
    pub audit_cost: Decimal,
    #[serde(default)]
    pub unpriced: i64,
}

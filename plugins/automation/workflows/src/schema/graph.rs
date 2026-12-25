use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Deserializer, de};
use tanuki::prelude::*;
use tanuki::schema::Invalid;
use tanuki::schema::subscription::SubscriptionInstruction;
use tanuki::schema::workflow::{StepId, WorkflowCodePolicy};
use tanuki::text;

text!(pub Language(1..=32) matching r"^[a-z][a-z0-9_-]{0,31}$");
text!(pub ResultField(1..=200) matching r"^(text|data(\.[a-zA-Z0-9_-]+)*)$");
text!(pub CodeSource(1..=16000) matching r"\S");
text!(#[derive(Default)] pub OutputPlugin(0..=64));
text!(#[derive(Default)] pub OutputTarget(0..=500, trim));
text!(#[derive(Default)] pub OutputTitle(0..=300, trim));

pub const TEXT_FIELD: &str = "text";

#[schema]
pub enum ConditionOperator {
    Equals,
    NotEquals,
    Contains,
    StartsWith,
    GreaterThan,
    LessThan,
    AtLeast,
    AtMost,
    Exists,
    Missing,
    Otherwise,
}

#[schema]
#[serde(untagged)]
pub enum Operand {
    Flag(bool),
    Integer(i64),
    Decimal(f64),
    Text(#[garde(length(chars, max = 500))] String),
}

#[schema]
pub struct ConnectionCondition {
    #[garde(custom(takes(&self.field, &self.value)))]
    pub operator: ConditionOperator,
    #[serde(default)]
    pub field: Option<ResultField>,
    #[serde(default)]
    #[garde(dive)]
    pub value: Option<Operand>,
}

impl ConnectionCondition {
    pub fn text_equals(text: impl Into<String>) -> Self {
        Self {
            operator: ConditionOperator::Equals,
            field: Some(TEXT_FIELD.parse().expect("text is a result field")),
            value: Some(Operand::Text(text.into())),
        }
    }
}

fn takes(
    field: &Option<ResultField>,
    value: &Option<Operand>,
) -> impl FnOnce(&ConditionOperator, &()) -> garde::Result {
    let problem = |operator| find_problem(operator, field.as_deref(), value.as_ref());
    move |operator, ()| problem(*operator).map_or(Ok(()), |problem| Err(garde::Error::new(problem)))
}

fn find_problem(
    operator: ConditionOperator,
    field: Option<&str>,
    value: Option<&Operand>,
) -> Option<&'static str> {
    use ConditionOperator::*;

    if operator == Otherwise {
        let bare = field.is_none() && value.is_none();
        return (!bare).then_some("Otherwise does not take a field or value.");
    }

    let Some(field) = field else {
        return Some("Choose a result field.");
    };

    if matches!(operator, Exists | Missing) {
        return value.is_some().then_some("Presence checks do not take a value.");
    }

    match (operator, value) {
        (_, None) => Some("Enter a comparison value."),
        (_, Some(Operand::Text(text))) if text.is_empty() => Some("Enter a comparison value."),
        (Contains | StartsWith, Some(Operand::Flag(_) | Operand::Integer(_) | Operand::Decimal(_))) => {
            Some("Use text for this comparison.")
        }
        (GreaterThan | LessThan | AtLeast | AtMost, Some(Operand::Flag(_) | Operand::Text(_))) => {
            Some("Use a number for this comparison.")
        }
        (_, Some(Operand::Flag(_) | Operand::Integer(_) | Operand::Decimal(_))) if field == TEXT_FIELD => {
            Some("Compare result text with text.")
        }
        _ => None,
    }
}

#[schema]
#[serde(deny_unknown_fields)]
pub struct TriggerStep {
    pub id: StepId,
    #[serde(flatten)]
    #[garde(dive)]
    pub position: Position,
    #[serde(default)]
    pub text: Option<SubscriptionInstruction>,
}

impl TriggerStep {
    pub fn new(id: StepId, text: Option<SubscriptionInstruction>) -> Self {
        Self { id, position: Position::default(), text }
    }
}

#[schema]
#[derive(Copy, Default, Eq)]
pub struct Position {
    #[serde(default)]
    #[garde(range(min = -100_000, max = 100_000))]
    #[schemars(range(min = -100_000, max = 100_000))]
    #[schema(minimum = -100_000, maximum = 100_000)]
    pub x: i32,
    #[serde(default)]
    #[garde(range(min = -100_000, max = 100_000))]
    #[schemars(range(min = -100_000, max = 100_000))]
    #[schema(minimum = -100_000, maximum = 100_000)]
    pub y: i32,
}

#[schema]
pub struct Connection {
    #[garde(length(min = 1, max = 128))]
    #[schemars(length(min = 1, max = 128))]
    #[schema(min_items = 1, max_items = 128)]
    pub inputs: Vec<StepId>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[garde(dive)]
    pub input_conditions: BTreeMap<StepId, ConnectionCondition>,
}

impl Connection {
    pub fn to(input: StepId) -> Self {
        Self { inputs: vec![input], input_conditions: BTreeMap::new() }
    }

    pub fn when(input: StepId, condition: ConnectionCondition) -> Self {
        Self { inputs: vec![input.clone()], input_conditions: BTreeMap::from([(input, condition)]) }
    }
}

#[schema]
#[derive(Eq)]
pub struct DecisionExample {
    pub input: SubscriptionInstruction,
    pub expected: SubscriptionInstruction,
}

#[schema]
#[serde(deny_unknown_fields)]
pub struct AgentStep {
    pub id: StepId,
    #[serde(flatten)]
    #[garde(dive)]
    pub position: Position,
    #[serde(flatten)]
    #[garde(dive)]
    pub connection: Connection,
    pub bot_id: Uuid,
    pub instruction: SubscriptionInstruction,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[garde(length(max = 6))]
    #[schemars(length(max = 6))]
    #[schema(max_items = 6)]
    pub examples: Vec<DecisionExample>,
}

#[schema]
#[serde(deny_unknown_fields)]
pub struct CodeStep {
    pub id: StepId,
    #[serde(flatten)]
    #[garde(dive)]
    pub position: Position,
    #[serde(flatten)]
    #[garde(dive)]
    pub connection: Connection,
    #[serde(default = "python")]
    pub language: Language,
    #[garde(dive)]
    pub policy: WorkflowCodePolicy,
    pub source: CodeSource,
}

pub fn python() -> Language {
    "python".parse().expect("python is a language name")
}

#[schema]
pub enum OutputDelivery {
    Activity,
    Notification,
    Origin,
    Plugin,
}

#[schema]
#[serde(deny_unknown_fields)]
pub struct OutputStep {
    pub id: StepId,
    #[serde(flatten)]
    #[garde(dive)]
    pub position: Position,
    #[serde(flatten)]
    #[garde(dive)]
    pub connection: Connection,
    pub delivery: OutputDelivery,
    #[serde(default)]
    pub plugin: OutputPlugin,
    #[serde(default)]
    pub target: OutputTarget,
    #[serde(default)]
    pub title: OutputTitle,
}

#[schema]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkflowStep {
    Trigger(#[garde(dive)] TriggerStep),
    Agent(#[garde(dive)] AgentStep),
    Code(#[garde(dive)] CodeStep),
    Output(#[garde(dive)] OutputStep),
}

impl WorkflowStep {
    pub fn id(&self) -> &StepId {
        match self {
            Self::Trigger(step) => &step.id,
            Self::Agent(step) => &step.id,
            Self::Code(step) => &step.id,
            Self::Output(step) => &step.id,
        }
    }

    pub fn connection(&self) -> Option<&Connection> {
        match self {
            Self::Trigger(_) => None,
            Self::Agent(step) => Some(&step.connection),
            Self::Code(step) => Some(&step.connection),
            Self::Output(step) => Some(&step.connection),
        }
    }

    pub fn inputs(&self) -> &[StepId] {
        self.connection().map_or(&[], |connection| &connection.inputs)
    }

    pub fn condition(&self, input: &StepId) -> Option<&ConnectionCondition> {
        self.connection()?.input_conditions.get(input)
    }

    fn is_reply(&self) -> bool {
        matches!(self, Self::Output(output) if output.delivery == OutputDelivery::Origin)
    }

    fn position_mut(&mut self) -> &mut Position {
        match self {
            Self::Trigger(step) => &mut step.position,
            Self::Agent(step) => &mut step.position,
            Self::Code(step) => &mut step.position,
            Self::Output(step) => &mut step.position,
        }
    }
}

#[schema]
pub struct WorkflowGraph {
    #[serde(deserialize_with = "read_steps")]
    #[garde(length(min = 2, max = 128), dive)]
    #[schemars(length(min = 2, max = 128))]
    #[schema(min_items = 2, max_items = 128)]
    steps: Vec<WorkflowStep>,
}

fn read_steps<'de, D: Deserializer<'de>>(source: D) -> Result<Vec<WorkflowStep>, D::Error> {
    let steps = Vec::deserialize(source)?;
    find_flaw(&steps).map_or(Ok(steps), |flaw| Err(de::Error::custom(flaw)))
}

impl WorkflowGraph {
    pub fn new(steps: Vec<WorkflowStep>) -> Result<Self> {
        if let Some(flaw) = find_flaw(&steps) {
            return Err(Invalid::new("steps", flaw).into());
        }

        Ok(Self { steps })
    }

    pub fn steps(&self) -> &[WorkflowStep] {
        &self.steps
    }

    pub fn find(&self, id: &StepId) -> Option<&WorkflowStep> {
        self.steps.iter().find(|step| step.id() == id)
    }

    pub fn ordered(&self) -> Vec<&WorkflowStep> {
        order(&self.steps)
    }

    pub fn trigger(&self) -> &TriggerStep {
        let trigger = self.steps.iter().find_map(|step| match step {
            WorkflowStep::Trigger(trigger) => Some(trigger),
            _ => None,
        });
        trigger.expect("a graph is built with one trigger")
    }

    pub fn children<'a>(&'a self, id: &'a StepId) -> impl Iterator<Item = &'a WorkflowStep> {
        self.steps.iter().filter(move |step| step.inputs().contains(id))
    }

    pub fn has_children(&self, id: &StepId) -> bool {
        self.children(id).next().is_some()
    }

    pub fn agents(&self) -> impl Iterator<Item = &AgentStep> {
        self.steps.iter().filter_map(|step| match step {
            WorkflowStep::Agent(agent) => Some(agent),
            _ => None,
        })
    }

    pub fn code_steps(&self) -> impl Iterator<Item = &CodeStep> {
        self.steps.iter().filter_map(|step| match step {
            WorkflowStep::Code(code) => Some(code),
            _ => None,
        })
    }

    pub fn outputs(&self) -> impl Iterator<Item = &OutputStep> {
        self.steps.iter().filter_map(|step| match step {
            WorkflowStep::Output(output) => Some(output),
            _ => None,
        })
    }

    pub fn roots(&self) -> impl Iterator<Item = &AgentStep> {
        let trigger = &self.trigger().id;
        self.agents().filter(move |agent| agent.connection.inputs.contains(trigger))
    }

    pub fn is_root(&self, id: &StepId) -> bool {
        self.roots().any(|root| root.id == *id)
    }

    pub fn reads_first_answer(&self) -> bool {
        let reply = self.reply().map(|reply| &reply.id);
        self.roots().next().is_some_and(|agent| {
            !agent.examples.is_empty() || self.children(&agent.id).any(|child| Some(child.id()) != reply)
        })
    }

    pub fn direct(&self) -> bool {
        self.children(&self.trigger().id).any(|child| !matches!(child, WorkflowStep::Agent(_)))
    }

    pub fn reply(&self) -> Option<&OutputStep> {
        self.outputs().find(|output| output.delivery == OutputDelivery::Origin)
    }

    pub fn decisions(&self) -> impl Iterator<Item = &AgentStep> {
        self.agents().filter(|agent| !agent.examples.is_empty())
    }

    pub fn examples(&self) -> impl Iterator<Item = (&AgentStep, &DecisionExample)> {
        self.decisions().flat_map(|agent| agent.examples.iter().map(move |example| (agent, example)))
    }

    pub fn bot_ids(&self) -> impl Iterator<Item = Uuid> {
        self.agents().map(|agent| agent.bot_id)
    }

    pub fn runs_code(&self) -> bool {
        self.code_steps().next().is_some()
    }

    pub fn requires_owner(&self) -> bool {
        self.runs_code() || self.outputs().any(|output| output.delivery == OutputDelivery::Plugin)
    }

    pub fn without_positions(&self) -> Self {
        let mut graph = self.clone();
        graph.steps.iter_mut().for_each(|step| *step.position_mut() = Position::default());
        graph
    }

    pub fn same_plan(&self, other: &Self) -> bool {
        self.without_positions() == other.without_positions()
    }
}

fn order(steps: &[WorkflowStep]) -> Vec<&WorkflowStep> {
    let mut ordered: Vec<&WorkflowStep> = Vec::with_capacity(steps.len());
    let mut waiting: Vec<&WorkflowStep> = steps.iter().collect();

    loop {
        let reached = |input: &StepId| ordered.iter().position(|step| step.id() == input);
        let (mut ready, blocked): (Vec<_>, Vec<_>) =
            waiting.into_iter().partition(|step| step.inputs().iter().all(|input| reached(input).is_some()));

        if ready.is_empty() {
            return ordered;
        }

        ready.sort_by_key(|step| step.inputs().iter().filter_map(reached).max());
        ordered.extend(ready);
        waiting = blocked;
    }
}

fn find_flaw(steps: &[WorkflowStep]) -> Option<&'static str> {
    find_condition_flaw(steps).or_else(|| find_connection_flaw(steps))
}

fn find_condition_flaw(steps: &[WorkflowStep]) -> Option<&'static str> {
    let mut fallbacks = HashSet::new();

    for step in steps {
        let Some(Connection { inputs, input_conditions }) = step.connection() else {
            continue;
        };

        if input_conditions.keys().any(|input| !inputs.contains(input)) {
            return Some("Conditions must belong to a connected input.");
        }

        if step.is_reply() && !input_conditions.is_empty() {
            return Some("Direct replies cannot be conditional.");
        }

        for (input, condition) in input_conditions {
            if condition.operator == ConditionOperator::Otherwise && !fallbacks.insert(input) {
                return Some("Choose only one otherwise path per step.");
            }
        }
    }

    None
}

fn find_connection_flaw(steps: &[WorkflowStep]) -> Option<&'static str> {
    let identifiers: HashSet<_> = steps.iter().map(WorkflowStep::id).collect();
    let mut triggers = steps.iter().filter_map(|step| match step {
        WorkflowStep::Trigger(trigger) => Some(trigger),
        _ => None,
    });

    let (Some(trigger), None) = (triggers.next(), triggers.next()) else {
        return Some("Use unique step IDs and exactly one trigger.");
    };
    if identifiers.len() != steps.len() {
        return Some("Use unique step IDs and exactly one trigger.");
    }

    for Connection { inputs, input_conditions } in steps.iter().filter_map(WorkflowStep::connection) {
        if inputs.iter().collect::<HashSet<_>>().len() != inputs.len() {
            return Some("Connect each pair of steps just once.");
        }
        if inputs.iter().any(|input| !identifiers.contains(input)) {
            return Some("Choose an existing input step.");
        }
        if inputs.contains(&trigger.id) && (inputs.len() != 1 || !input_conditions.is_empty()) {
            return Some("Connect the trigger without other inputs or conditions.");
        }
    }

    if let Some(flaw) = find_entry_flaw(steps, trigger) {
        return Some(flaw);
    }

    (order(steps).len() < steps.len()).then_some("Remove loops from the workflow.")
}

fn find_entry_flaw(steps: &[WorkflowStep], trigger: &TriggerStep) -> Option<&'static str> {
    let (roots, direct): (Vec<_>, Vec<_>) = steps
        .iter()
        .filter(|step| step.inputs().contains(&trigger.id))
        .partition(|step| matches!(step, WorkflowStep::Agent(_)));

    if direct.is_empty() {
        return None;
    }
    if !roots.is_empty() {
        return Some("Use either agent roots or direct steps after the trigger.");
    }
    if steps.iter().any(WorkflowStep::is_reply) {
        return Some("A direct workflow cannot reply as an agent.");
    }

    let fixed = direct.iter().any(|step| matches!(step, WorkflowStep::Output(_)));
    (fixed && trigger.text.is_none()).then_some("Provide text on the trigger for a fixed output.")
}

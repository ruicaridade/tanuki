use std::collections::BTreeMap;

use serde_json::Value;
use tanuki::prelude::*;
use tanuki::schema::workflow::StepId;

use crate::schema::WorkflowGraph;

#[schema]
#[derive(Default)]
pub struct SimulationResult {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    #[schema(value_type = Object)]
    pub data: Value,
}

#[schema]
pub struct SimulationCase {
    #[garde(length(chars, min = 1, max = 120))]
    #[schemars(length(min = 1, max = 120))]
    #[schema(min_length = 1, max_length = 120)]
    pub name: String,
    #[serde(default)]
    #[garde(length(max = 128))]
    #[schemars(extend("maxProperties" = 128))]
    pub results: BTreeMap<StepId, SimulationResult>,
    #[serde(default)]
    #[garde(length(max = 128))]
    #[schemars(length(max = 128))]
    #[schema(max_items = 128)]
    pub blocked: Vec<StepId>,
    #[serde(default)]
    #[garde(length(max = 128))]
    #[schemars(length(max = 128))]
    #[schema(max_items = 128)]
    pub expected_outputs: Option<Vec<StepId>>,
}

impl SimulationCase {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), results: BTreeMap::new(), blocked: Vec::new(), expected_outputs: None }
    }
}

#[schema]
pub struct SimulationCreate {
    #[garde(dive)]
    pub graph: WorkflowGraph,
    #[serde(default)]
    #[garde(length(max = 24), dive)]
    #[schemars(length(max = 24))]
    #[schema(max_items = 24)]
    pub cases: Vec<SimulationCase>,
}

#[schema]
pub struct SimulationRun {
    pub name: String,
    pub ran: Vec<StepId>,
    pub skipped: Vec<StepId>,
    pub blocked: Vec<StepId>,
    pub outputs: Vec<StepId>,
}

#[schema]
pub struct SimulationDetail {
    pub runs: Vec<SimulationRun>,
    pub errors: Vec<String>,
}

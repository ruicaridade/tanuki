use std::fmt::Write;

use chrono::Duration;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::error::Result;
use crate::schema::{JsonObject, schema};
use crate::text;

pub const RUN_GRACE: Duration = Duration::minutes(15);

text!(pub StepId(1..=48) matching r"^[a-zA-Z0-9_-]{1,48}$");

#[schema]
#[derive(Eq)]
pub struct WorkflowStepRun {
    pub workflow_id: Uuid,
    pub run_id: Uuid,
    pub step_id: StepId,
}

impl WorkflowStepRun {
    pub fn key(&self, event_type: &str) -> String {
        format!("{event_type}:{}:{}:{}", self.workflow_id, self.run_id, self.step_id)
    }
}

#[schema]
pub struct WorkflowFile {
    pub provider: String,
    pub identifier: String,
    pub name: String,
    pub media_type: String,
}

#[schema]
#[derive(Default)]
pub struct WorkflowResult {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    #[schema(value_type = Object)]
    pub data: Value,
    #[serde(default)]
    pub files: Vec<WorkflowFile>,
}

impl WorkflowResult {
    pub fn text(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    pub fn with(mut self, field: &str, value: impl Serialize) -> Result<Self> {
        let value = serde_json::to_value(value)?;

        match &mut self.data {
            Value::Object(fields) => {
                fields.insert(field.to_owned(), value);
            }
            data => *data = JsonObject::from_iter([(field.to_owned(), value)]).into(),
        }

        Ok(self)
    }

    pub fn with_file(mut self, file: WorkflowFile) -> Self {
        self.files.push(file);
        self
    }

    pub fn compact(&self) -> Result<JsonObject> {
        let mut fields = JsonObject::new();

        if !self.text.is_empty() {
            fields.insert("text".to_owned(), self.text.clone().into());
        }

        if !self.data.is_null() {
            fields.insert("data".to_owned(), self.data.clone());
        }

        if !self.files.is_empty() {
            fields.insert("files".to_owned(), serde_json::to_value(&self.files)?);
        }

        Ok(fields)
    }

    pub fn render(&self, structured: bool) -> Result<String> {
        if (!structured && !self.text.is_empty()) || (self.data.is_null() && self.files.is_empty()) {
            return Ok(self.text.clone());
        }

        Ok(serde_json::to_string(&self.compact()?)?)
    }
}

#[schema]
pub struct WorkflowInput {
    pub step_id: StepId,
    pub result: WorkflowResult,
}

#[schema]
pub struct WorkflowInvocation {
    #[serde(default)]
    pub title: String,
    pub step: WorkflowStepRun,
    pub inputs: Vec<WorkflowInput>,
}

impl WorkflowInvocation {
    pub fn text(&self, structured: bool) -> Result<String> {
        if let [only] = self.inputs.as_slice() {
            return only.result.render(structured);
        }

        let mut text = String::new();

        for (index, input) in self.inputs.iter().enumerate() {
            let separator = if index == 0 { "" } else { "\n\n" };
            let result = input.result.render(structured)?;
            let _ = write!(text, "{separator}Result {}\n{result}", index + 1);
        }

        Ok(text)
    }

    pub fn result(&self) -> Result<WorkflowResult> {
        if let [only] = self.inputs.as_slice() {
            return Ok(only.result.clone());
        }

        let mut data = Vec::new();

        for input in &self.inputs {
            let mut fields = JsonObject::from_iter([("step_id".to_owned(), input.step_id.as_str().into())]);
            let result = input.result.compact()?;

            if !result.is_empty() {
                fields.insert("result".to_owned(), result.into());
            }

            data.push(Value::Object(fields));
        }

        Ok(WorkflowResult { data: data.into(), ..WorkflowResult::default() })
    }
}

#[schema]
pub enum CodeIsolation {
    Isolated,
    Local,
}

#[schema]
#[derive(Copy, Eq)]
pub struct WorkflowCodePolicy {
    pub isolation: CodeIsolation,
    pub network: bool,
    #[serde(default = "default_timeout")]
    #[garde(range(min = 1, max = 600))]
    #[schemars(range(min = 1, max = 600))]
    #[schema(minimum = 1, maximum = 600)]
    pub timeout_seconds: u32,
}

fn default_timeout() -> u32 {
    30
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowDelivery {
    pub target: String,
    pub text: String,
    pub title: String,
    pub source_id: Option<Uuid>,
}

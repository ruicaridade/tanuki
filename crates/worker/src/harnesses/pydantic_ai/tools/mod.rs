mod delegate;
mod kit;
mod managed;
mod plan;
mod skills;
mod web;

pub use kit::Kit;
pub use managed::Managed;
pub use skills::SkillLibrary;

use std::sync::Arc;

use rig_core::completion::ToolDefinition;
use rig_core::tool::{
    DynamicTool, IntoToolOutput, Tool, ToolExecutionError, ToolOutput, decode_args, tool_definition,
};
use serde_json::Value;

use super::error::AgentError;
use super::messages::{Outcome, ToolCall, ToolReturn};
use super::wire;

pub type ToolAnswer = Result<ToolOutput, ToolExecutionError>;

pub struct Toolbox {
    managed: Option<Arc<Managed>>,
    local: Vec<DynamicTool>,
    schema: String,
}

impl Toolbox {
    pub fn new(managed: Option<Arc<Managed>>, local: Vec<DynamicTool>) -> Result<Self, AgentError> {
        let mut toolbox = Self {
            managed,
            local,
            schema: String::new(),
        };
        toolbox.schema = serde_json::to_string(&toolbox.definitions())?;

        Ok(toolbox)
    }

    pub fn definitions(&self) -> Vec<ToolDefinition> {
        let managed = self
            .managed
            .iter()
            .flat_map(|managed| managed.definitions().to_vec());
        let local = self
            .local
            .iter()
            .filter(|tool| !self.is_managed(tool.name().as_str()))
            .map(DynamicTool::definition);

        managed.chain(local).collect()
    }

    pub fn schema(&self) -> &str {
        &self.schema
    }

    pub fn is_managed(&self, name: &str) -> bool {
        self.managed.as_ref().is_some_and(|managed| managed.has(name))
    }

    pub async fn call(&self, call: &ToolCall) -> Result<ToolReturn, AgentError> {
        let answer = match call.arguments() {
            Some(arguments) => match &self.managed {
                Some(managed) if managed.has(&call.tool_name) => {
                    managed
                        .call(&call.tool_name, &call.tool_call_id, arguments)
                        .await?
                }
                _ => self.call_local(&call.tool_name, Value::Object(arguments)).await,
            },
            None => Err(ToolExecutionError::invalid_args(
                "The arguments aren't a valid JSON object",
            )),
        };

        let (output, outcome) = match answer {
            Ok(output) => (output, Outcome::Success),
            Err(error) => (error.model_output().clone(), Outcome::Failed),
        };
        Ok(ToolReturn::new(
            call,
            wire::answer_content(output.as_content()),
            outcome,
        ))
    }

    async fn call_local(&self, name: &str, arguments: Value) -> ToolAnswer {
        match self.local.iter().find(|tool| tool.name().as_str() == name) {
            Some(tool) => tool.run(arguments).await,
            None => Err(ToolExecutionError::not_found(format!(
                "There is no tool named {name}"
            ))),
        }
    }
}

pub fn dynamic<Kind: Tool + 'static>(tool: Kind) -> DynamicTool {
    let definition = tool_definition(&tool);
    let tool = Arc::new(tool);

    DynamicTool::new_with_context(
        definition.name,
        definition.description,
        definition.parameters,
        move |context, arguments| {
            let tool = Arc::clone(&tool);

            Box::pin(async move {
                let arguments = decode_args::<Kind::Args>(&arguments)
                    .map_err(|error| ToolExecutionError::invalid_args(error.to_string()))?;

                tool.call(context, arguments)
                    .await
                    .map_err(|error| tool.map_error(error))?
                    .into_tool_output()
            })
        },
    )
}

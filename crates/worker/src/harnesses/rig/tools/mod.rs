mod delegate;
mod files;
mod kit;
mod mcp;
mod plan;
mod shell;
mod skills;
mod web;

pub use kit::Kit;
pub use mcp::core_tools;
pub use skills::SkillLibrary;

use std::sync::Arc;

use rig_agent::tool::ToolSet;
use rig_core::completion::ToolDefinition;
use rig_core::message::ToolCall;
use rig_core::tool::{ToolContext, ToolExecutionError, ToolResult};
use rig_rmcp::McpMeta;
use rmcp::ServiceError;
use rmcp::model::RequestMetaObject;
use tanuki_protocol::CALL_ID_META;

use super::error::AgentError;

pub struct Toolbox {
    managed: ToolSet,
    every: ToolSet,
    schema: String,
}

impl Toolbox {
    pub fn new(managed: &ToolSet, local: &ToolSet) -> Result<Self, AgentError> {
        let mut every = managed.clone();
        for (name, tool) in local.iter() {
            if !managed.contains(name) {
                every.add_registered_tool(tool.clone());
            }
        }

        let schema = serde_json::to_string(&every.tool_definitions())?;
        Ok(Self { managed: managed.clone(), every, schema })
    }

    pub fn definitions(&self) -> Vec<Arc<ToolDefinition>> {
        self.every.tool_definitions()
    }

    pub fn schema(&self) -> &str {
        &self.schema
    }

    pub fn is_managed(&self, name: &str) -> bool {
        self.managed.contains(name)
    }

    pub async fn call(&self, call: &ToolCall) -> Result<ToolResult, AgentError> {
        let mut meta = RequestMetaObject::new();
        meta.insert(CALL_ID_META.to_owned(), call.id.wire().into());
        let mut context = ToolContext::new();
        context.insert(McpMeta(meta)).map_err(|error| Box::new(ToolExecutionError::from(error)))?;

        let function = &call.function;
        let result =
            self.every.execute(function.name.as_str(), function.arguments_json(), &mut context).await;

        match result.error().filter(|error| was_cut_off(error)) {
            Some(error) => Err(AgentError::ToolCall(error.to_string())),
            None => Ok(result),
        }
    }
}

fn was_cut_off(error: &ToolExecutionError) -> bool {
    match error.downcast_ref::<ServiceError>() {
        Some(ServiceError::McpError(_)) | None => false,
        Some(_) => true,
    }
}

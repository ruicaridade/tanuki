mod delegate;
mod files;
mod kit;
mod mcp;
mod plan;
mod schema;
mod shell;
mod skills;
mod tool;
mod web;

pub use kit::Kit;
pub use mcp::core_tools;
pub use skills::SkillLibrary;
pub use tool::Tool;

use std::sync::Arc;

use tanuki_provider::{ToolCall, ToolContent, ToolDefinition, ToolResult};
use tracing::warn;

use super::error::AgentError;
use tool::ToolError;

const FAILED: &str = "the tool failed";

pub struct Toolbox {
    tools: Vec<Listed>,
    schema: String,
}

struct Listed {
    definition: Arc<ToolDefinition>,
    tool: Arc<dyn Tool>,
    is_managed: bool,
}

impl Toolbox {
    pub fn new(managed: &[Arc<dyn Tool>], local: &[Arc<dyn Tool>]) -> Result<Self, AgentError> {
        let managed = managed.iter().map(|tool| (tool, true));
        let mut tools: Vec<Listed> = Vec::new();

        for (tool, is_managed) in managed.chain(local.iter().map(|tool| (tool, false))) {
            let definition = Arc::new(tool.definition());
            if tools.iter().all(|listed| listed.definition.name != definition.name) {
                tools.push(Listed { definition, tool: Arc::clone(tool), is_managed });
            }
        }

        let definitions: Vec<_> = tools.iter().map(|listed| listed.definition.as_ref()).collect();
        let schema = serde_json::to_string(&definitions)?;
        Ok(Self { tools, schema })
    }

    pub fn definitions(&self) -> Vec<Arc<ToolDefinition>> {
        self.tools.iter().map(|listed| Arc::clone(&listed.definition)).collect()
    }

    pub fn schema(&self) -> &str {
        &self.schema
    }

    pub fn is_managed(&self, name: &str) -> bool {
        self.find(name).is_some_and(|listed| listed.is_managed)
    }

    pub async fn call(&self, call: &ToolCall) -> Result<ToolResult, AgentError> {
        let name = &call.name;
        let result = match self.find(name) {
            Some(listed) => listed.tool.call(call).await,
            None => Err(ToolError::Told(format!("tool `{name}` not found"))),
        };

        let failure = match result {
            Ok(content) => return Ok(answered(call, content, false)),
            Err(ToolError::Told(reason)) => vec![ToolContent::text(reason)],
            Err(ToolError::Reported(content)) => content,
            Err(ToolError::Hidden(error)) => {
                warn!(tool = %name, %error, "a tool failed");
                vec![ToolContent::text(FAILED)]
            }
            Err(ToolError::CutOff(reason)) => return Err(AgentError::ToolCall(reason)),
        };
        Ok(answered(call, failure, true))
    }

    fn find(&self, name: &str) -> Option<&Listed> {
        self.tools.iter().find(|listed| listed.definition.name == name)
    }
}

pub fn answered(call: &ToolCall, content: Vec<ToolContent>, is_error: bool) -> ToolResult {
    ToolResult { call: call.id.clone(), name: call.name.clone(), content, is_error }
}

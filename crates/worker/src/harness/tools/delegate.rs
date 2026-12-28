use std::sync::Arc;

use async_trait::async_trait;
use schemars::JsonSchema;
use serde::Deserialize;
use tanuki_provider::{Session, ToolCall, ToolContent, ToolDefinition};

use super::Kit;
use super::tool::{Tool, ToolError, arguments, define};
use crate::harness::turn::Turn;

pub struct DelegateTask {
    pub kit: Arc<Kit>,
    pub depth: usize,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Task {
    task: String,
}

#[async_trait]
impl Tool for DelegateTask {
    fn definition(&self) -> ToolDefinition {
        define::<Task>(
            "delegate_task",
            "Give a self-contained task to another agent with your instructions and tools, and get its answer. It \
         sees nothing of this conversation, so include everything it needs.",
        )
    }

    async fn call(&self, call: &ToolCall) -> Result<Vec<ToolContent>, ToolError> {
        let task: Task = arguments(call)?;
        let agent = self.kit.agent(self.depth, None).map_err(ToolError::hidden)?;

        let mut turn = Turn::start(Session::default(), &task.task);

        let answer = agent.run(&mut turn).await.map_err(ToolError::hidden)?;
        Ok(vec![ToolContent::text(answer)])
    }
}

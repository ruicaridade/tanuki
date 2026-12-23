use std::sync::Arc;

use rig_core::tool::{Tool, ToolContext, ToolExecutionError, args_schema};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::Kit;
use crate::harnesses::rig::session::Session;
use crate::harnesses::rig::turn::Turn;

pub struct DelegateTask {
    pub kit: Arc<Kit>,
    pub depth: usize,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Task {
    task: String,
}

impl Tool for DelegateTask {
    const NAME: &'static str = "delegate_task";
    type Args = Task;
    type Output = String;
    type Error = ToolExecutionError;

    fn description(&self) -> String {
        "Give a self-contained task to another agent with your instructions and tools, and get its answer. It \
         sees nothing of this conversation, so include everything it needs."
            .to_owned()
    }

    fn parameters(&self) -> Value {
        args_schema::<Task>()
    }

    async fn call(&self, _: &mut ToolContext, task: Task) -> Result<String, ToolExecutionError> {
        let agent = self.kit.agent(self.depth, None).map_err(ToolExecutionError::from_error)?;

        let mut turn = Turn::start(Session::default(), &task.task).map_err(ToolExecutionError::from_error)?;

        agent.run(&mut turn).await.map_err(ToolExecutionError::from_error)
    }
}

use async_trait::async_trait;
use schemars::JsonSchema;
use serde::Deserialize;
use tanuki_provider::{ToolCall, ToolContent, ToolDefinition};

use super::tool::{Tool, ToolError, arguments, define};

pub struct WritePlan;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    steps: Vec<Step>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Step {
    content: String,
    status: Status,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Status {
    Pending,
    InProgress,
    Completed,
}

impl Status {
    const fn mark(self) -> &'static str {
        match self {
            Self::Pending => "[ ]",
            Self::InProgress => "[>]",
            Self::Completed => "[x]",
        }
    }
}

#[async_trait]
impl Tool for WritePlan {
    fn definition(&self) -> ToolDefinition {
        define::<Plan>(
            "write_plan",
            "Write down the plan for work that takes several steps, and replace it as steps start and finish. \
         Send every step each time and keep one step in progress.",
        )
    }

    async fn call(&self, call: &ToolCall) -> Result<Vec<ToolContent>, ToolError> {
        let plan: Plan = arguments(call)?;
        let lines: Vec<String> =
            plan.steps.iter().map(|step| format!("{} {}", step.status.mark(), step.content)).collect();

        Ok(vec![ToolContent::text(lines.join("\n"))])
    }
}

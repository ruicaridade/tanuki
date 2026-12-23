use rig_core::tool::{Tool, ToolContext, ToolExecutionError, args_schema};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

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

impl Tool for WritePlan {
    const NAME: &'static str = "write_plan";
    type Args = Plan;
    type Output = String;
    type Error = ToolExecutionError;

    fn description(&self) -> String {
        "Write down the plan for work that takes several steps, and replace it as steps start and finish. \
         Send every step each time and keep one step in progress."
            .to_owned()
    }

    fn parameters(&self) -> Value {
        args_schema::<Plan>()
    }

    async fn call(&self, _: &mut ToolContext, plan: Plan) -> Result<String, ToolExecutionError> {
        let lines: Vec<String> = plan
            .steps
            .iter()
            .map(|step| format!("{} {}", step.status.mark(), step.content))
            .collect();

        Ok(lines.join("\n"))
    }
}

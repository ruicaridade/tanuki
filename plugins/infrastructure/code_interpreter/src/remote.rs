use std::time::Duration;

use aws_sdk_bedrockagentcore::Client;
use aws_sdk_bedrockagentcore::config::Config;
use aws_sdk_bedrockagentcore::config::retry::RetryConfig;
use aws_sdk_bedrockagentcore::config::timeout::TimeoutConfig;
use aws_sdk_bedrockagentcore::primitives::Blob;
use tanuki::prelude::*;
use tanuki::protocol::{WorkflowCommand, WorkflowOutput};
use tanuki::services::{Command, CommandOutput, Commands};

use crate::errors::{explained, failed};

const JSON: &str = "application/json";
const GRACE: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct RemoteInterpreter {
    client: Client,
    arn: String,
    timeout_seconds: u32,
}

impl RemoteInterpreter {
    pub fn new(client: Client, arn: String, timeout_seconds: u32) -> Self {
        Self { client, arn, timeout_seconds }
    }

    fn limit(&self) -> Duration {
        Duration::from_secs(self.timeout_seconds.into())
    }
}

#[async_trait]
impl Commands for RemoteInterpreter {
    async fn run(&self, command: Command) -> Result<CommandOutput> {
        if !command.environment.is_empty() || command.timeout != Some(self.limit()) {
            return Err(failed("Unsupported workflow command").into());
        }

        let command =
            WorkflowCommand { command: command.arguments, timeout: self.timeout_seconds, offline: true };
        let timeouts = TimeoutConfig::builder().read_timeout(self.limit() + GRACE).build();
        let once = Config::builder().retry_config(RetryConfig::disabled()).timeout_config(timeouts);

        let answer = self
            .client
            .invoke_agent_runtime()
            .agent_runtime_arn(&self.arn)
            .runtime_session_id(Uuid::new_v4().to_string())
            .content_type(JSON)
            .accept(JSON)
            .payload(Blob::new(serde_json::to_vec(&command)?))
            .customize()
            .config_override(once)
            .send()
            .await
            .map_err(|error| {
                failed(format!("the workflow runtime couldn't be invoked ({})", explained(&error)))
            })?;
        let body = answer
            .response
            .collect()
            .await
            .map_err(|error| failed(format!("the workflow runtime's answer was cut off: {error}")))?;
        let WorkflowOutput { exit_code, stdout, stderr } = serde_json::from_slice(&body.into_bytes())
            .map_err(|error| failed(format!("the workflow runtime's answer can't be read: {error}")))?;

        Ok(CommandOutput { exit_code, stdout, stderr })
    }
}

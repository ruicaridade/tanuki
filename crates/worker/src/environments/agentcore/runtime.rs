use async_trait::async_trait;
use aws_config::SdkConfig;
use aws_sdk_bedrockagentcore::Client;
use aws_sdk_bedrockagentcore::config::Config;
use aws_sdk_bedrockagentcore::config::retry::RetryConfig;
use aws_sdk_bedrockagentcore::config::timeout::TimeoutConfig;
use aws_sdk_bedrockagentcore::error::DisplayErrorContext;
use aws_sdk_bedrockagentcore::primitives::Blob;
use tanuki_protocol::{EnvironmentKind, HarnessKind, HarnessResult};

use super::{AgentCoreError, Invocation, Outcome};
use crate::channel::Channel;
use crate::environments::Environment;
use crate::error::{Result, WorkerError};
use crate::settings::{SettingsError, WorkerSettings};
use crate::worker::time_limit;

const JSON: &str = "application/json";

pub struct AgentCoreRuntime {
    client: Client,
    arn: String,
}

impl AgentCoreRuntime {
    pub fn new(configuration: &SdkConfig, arn: impl Into<String>) -> Self {
        Self {
            client: Client::new(configuration),
            arn: arn.into(),
        }
    }
}

#[async_trait]
impl Environment for AgentCoreRuntime {
    fn validate(&self, settings: &WorkerSettings) -> Result<(), SettingsError> {
        let matches = settings.harness == HarnessKind::PydanticAi
            && settings.placement.environment == EnvironmentKind::AgentCore
            && settings.runtime_arn.as_ref() == Some(&self.arn);

        if matches {
            Ok(())
        } else {
            Err(SettingsError::Registration("AgentCore Runtime"))
        }
    }

    async fn execute(&self, channel: &Channel) -> Result<HarnessResult> {
        let job = channel.assignment();
        if job.placement.environment != EnvironmentKind::AgentCore {
            return Err(WorkerError::Mismatch("AgentCore environment"));
        }

        let timeouts = TimeoutConfig::builder().read_timeout(time_limit(job)?).build();
        let once = Config::builder()
            .retry_config(RetryConfig::disabled())
            .timeout_config(timeouts);
        let invocation = Invocation {
            assignment: job.clone(),
            sequence: channel.sequence().await,
        };
        let payload = serde_json::to_vec(&invocation).map_err(AgentCoreError::from)?;

        let reply = self
            .client
            .invoke_agent_runtime()
            .agent_runtime_arn(&self.arn)
            .runtime_session_id(job.execution.to_string())
            .content_type(JSON)
            .accept(JSON)
            .payload(Blob::new(payload))
            .customize()
            .config_override(once)
            .send()
            .await
            .map_err(|error| AgentCoreError::Invoke(DisplayErrorContext(error).to_string()))?;
        let body = reply
            .response
            .collect()
            .await
            .map_err(|error| AgentCoreError::CutOff(error.to_string()))?;

        let outcome: Outcome = serde_json::from_slice(&body.into_bytes()).map_err(AgentCoreError::from)?;
        channel.advance(outcome.sequence).await;
        Ok(outcome.result)
    }
}

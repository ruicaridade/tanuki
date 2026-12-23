mod errors;
mod frame;
mod provision;
mod remote;
mod sandbox;
mod settings;

use std::ops::RangeInclusive;
use std::time::Duration;

use aws_config::SdkConfig;
use aws_config::stalled_stream_protection::StalledStreamProtectionConfig;
use aws_config::timeout::TimeoutConfig;
use aws_sdk_bedrockagentcore::Client;
use aws_sdk_bedrockagentcorecontrol::Client as ControlClient;
use tanuki::prelude::*;
use tanuki::schema::workflow::{CodeIsolation, WorkflowCodePolicy};
use tanuki::services::Commands;
use tanuki::settings::from_env;

use crate::provision::Provisioner;
use crate::remote::RemoteInterpreter;
use crate::sandbox::Interpreter;
use crate::settings::CodeInterpreterSettings;

const TIMEOUT_SECONDS: RangeInclusive<u32> = 1..=600;

#[derive(Clone, Debug, Default)]
pub enum Location {
    #[default]
    Offline,
    Internet,
    Runtime {
        arn: String,
    },
}

#[derive(Clone, Debug)]
pub struct CodeInterpreterOptions {
    pub location: Location,
    pub workflow_code: Option<bool>,
    pub workflow_timeout_seconds: u32,
}

impl Default for CodeInterpreterOptions {
    fn default() -> Self {
        Self { location: Location::Offline, workflow_code: None, workflow_timeout_seconds: 30 }
    }
}

#[plugin("code_interpreter", roles(Sandbox))]
pub struct CodeInterpreter {
    location: Location,
    settings: CodeInterpreterSettings,
    policy: Option<WorkflowCodePolicy>,
}

impl CodeInterpreter {
    pub fn new(options: CodeInterpreterOptions) -> Result<Self> {
        let CodeInterpreterOptions { location, workflow_code, workflow_timeout_seconds } = options;

        if !TIMEOUT_SECONDS.contains(&workflow_timeout_seconds) {
            let reason = "Workflow code needs a timeout between 1 and 600 seconds";
            return Err(PluginError::registration(reason).into());
        }

        let settings: CodeInterpreterSettings = from_env("TANUKI_CODE_INTERPRETER_")?;
        let policy = workflow_code.unwrap_or(settings.workflow_code).then_some(WorkflowCodePolicy {
            isolation: CodeIsolation::Isolated,
            network: matches!(location, Location::Internet),
            timeout_seconds: workflow_timeout_seconds,
        });

        Ok(Self { location, settings, policy })
    }

    async fn public_identifier(&self, aws: &SdkConfig) -> Result<String> {
        Ok(Provisioner::new(ControlClient::new(aws), &self.settings).ensure_public().await?)
    }
}

impl Load for CodeInterpreter {
    fn load() -> Result<Self> {
        Self::new(CodeInterpreterOptions::default())
    }
}

#[async_trait]
impl Plugin for CodeInterpreter {
    async fn start(&self, starting: &mut Starting) -> Result {
        let Some(policy) = self.policy else { return Ok(()) };
        let read_timeout = Duration::from_secs(starting.context.settings.turn_timeout);
        let aws = aws_config::from_env()
            .timeout_config(TimeoutConfig::builder().read_timeout(read_timeout).build())
            .stalled_stream_protection(StalledStreamProtectionConfig::disabled())
            .load()
            .await;
        let client = Client::new(&aws);

        let identifier = match &self.location {
            Location::Offline => self.settings.identifier.clone(),
            Location::Internet => self.public_identifier(&aws).await?,
            Location::Runtime { arn } => {
                let remote = RemoteInterpreter::new(client, arn.clone(), policy.timeout_seconds);
                starting.supply(Arc::new(remote));
                return Ok(());
            }
        };

        starting.supply(Arc::new(Interpreter::new(client, identifier, self.settings.timeout)));
        Ok(())
    }
}

#[async_trait]
impl Sandbox for CodeInterpreter {
    fn workflow_code(&self) -> Option<WorkflowCodePolicy> {
        self.policy
    }

    async fn workflow_workspace(&self, scope: &Scope) -> Result<Box<dyn Commands>> {
        match self.location {
            Location::Runtime { .. } => {
                Ok(Box::new(RemoteInterpreter::clone(&*scope.get::<RemoteInterpreter>().await?)))
            }
            _ => Ok(Box::new(scope.get::<Interpreter>().await?.sandbox())),
        }
    }
}

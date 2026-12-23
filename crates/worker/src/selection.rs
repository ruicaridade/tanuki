use std::sync::Arc;

use tanuki_protocol::HarnessKind;

use crate::environments::Environment;
use crate::environments::local::LocalRuntime;
use crate::error::Result;
use crate::harnesses::claude::Claude;
use crate::harnesses::codex::Codex;
use crate::settings::WorkerSettings;

pub async fn select(settings: &WorkerSettings) -> Result<Arc<dyn Environment>> {
    if let Some(arn) = &settings.runtime_arn {
        return agentcore(arn).await;
    }

    match settings.harness {
        HarnessKind::Claude => Ok(Arc::new(LocalRuntime::new(Claude::new(&settings.workspace_dir)))),
        HarnessKind::Codex => Ok(Arc::new(LocalRuntime::new(Codex::new(&settings.workspace_dir)))),
        HarnessKind::Rig => bedrock(settings).await,
    }
}

#[cfg(feature = "bedrock")]
async fn bedrock(settings: &WorkerSettings) -> Result<Arc<dyn Environment>> {
    use tanuki_protocol::WorkspaceKind;

    use crate::harnesses::rig::RigHarness;
    use crate::models::{BedrockModels, BedrockSettings, aws_configuration};
    use crate::workspaces::{CodeInterpreter, LocalWorkspace};

    let configuration = aws_configuration(BedrockSettings::from_environment()?.read_timeout()).await;
    let models = BedrockModels::new(&configuration);
    let harness = match settings.placement.workspace {
        WorkspaceKind::Local => {
            let workspace = LocalWorkspace::new(&settings.workspace_dir);
            RigHarness::new(models, workspace.with_shell_paths(settings.shell_paths.clone()))
        }
        WorkspaceKind::CodeInterpreter => RigHarness::new(models, CodeInterpreter::new(&configuration)),
    };

    Ok(Arc::new(LocalRuntime::new(harness)))
}

#[cfg(not(feature = "bedrock"))]
async fn bedrock(_: &WorkerSettings) -> Result<Arc<dyn Environment>> {
    Err(crate::settings::SettingsError::Feature("bedrock").into())
}

#[cfg(feature = "agentcore")]
async fn agentcore(arn: &str) -> Result<Arc<dyn Environment>> {
    use crate::environments::agentcore::AgentCoreRuntime;
    use crate::models::{BedrockSettings, aws_configuration};

    let configuration = aws_configuration(BedrockSettings::from_environment()?.read_timeout()).await;

    Ok(Arc::new(AgentCoreRuntime::new(&configuration, arn)))
}

#[cfg(not(feature = "agentcore"))]
async fn agentcore(_: &str) -> Result<Arc<dyn Environment>> {
    Err(crate::settings::SettingsError::Feature("agentcore").into())
}

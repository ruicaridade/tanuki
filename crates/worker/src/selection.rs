use std::sync::Arc;

use tanuki_protocol::HarnessKind;

use crate::error::Result;
use crate::harnesses::Harness;
use crate::harnesses::claude::Claude;
use crate::harnesses::codex::Codex;
use crate::settings::WorkerSettings;

pub async fn select(settings: &WorkerSettings) -> Result<Arc<dyn Harness>> {
    match settings.harness {
        HarnessKind::Claude => Ok(Arc::new(Claude::new(&settings.workspace_dir))),
        HarnessKind::Codex => Ok(Arc::new(Codex::new(&settings.workspace_dir))),
        HarnessKind::Rig => bedrock(settings).await,
    }
}

#[cfg(feature = "bedrock")]
async fn bedrock(settings: &WorkerSettings) -> Result<Arc<dyn Harness>> {
    use crate::harnesses::rig::RigHarness;
    use crate::models::{BedrockModels, BedrockSettings, aws_configuration};
    use crate::workspaces::LocalWorkspace;

    let configuration = aws_configuration(BedrockSettings::from_environment()?.read_timeout()).await;
    let workspace =
        LocalWorkspace::new(&settings.workspace_dir).with_shell_paths(settings.shell_paths.clone());

    Ok(Arc::new(RigHarness::new(BedrockModels::new(&configuration), workspace)))
}

#[cfg(not(feature = "bedrock"))]
async fn bedrock(_: &WorkerSettings) -> Result<Arc<dyn Harness>> {
    Err(crate::settings::SettingsError::Feature("bedrock").into())
}

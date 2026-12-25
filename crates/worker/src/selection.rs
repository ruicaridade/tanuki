use std::sync::Arc;

use tanuki_protocol::HarnessKind;

use crate::error::Result;
use crate::harnesses::Harness;
use crate::harnesses::claude::Claude;
use crate::harnesses::codex::Codex;
use crate::settings::WorkerSettings;

pub async fn select(settings: &WorkerSettings) -> Result<Arc<dyn Harness>> {
    match settings.harness {
        HarnessKind::Claude => Ok(Arc::new(Claude::default())),
        HarnessKind::Codex => Ok(Arc::new(Codex::default())),
        HarnessKind::Rig => bedrock().await,
    }
}

#[cfg(feature = "bedrock")]
async fn bedrock() -> Result<Arc<dyn Harness>> {
    use crate::harnesses::rig::RigHarness;
    use crate::models::{BedrockModels, BedrockSettings, aws_configuration};

    let configuration = aws_configuration(BedrockSettings::from_environment()?.read_timeout()).await;
    Ok(Arc::new(RigHarness::new(BedrockModels::new(&configuration))))
}

#[cfg(not(feature = "bedrock"))]
async fn bedrock() -> Result<Arc<dyn Harness>> {
    Err(crate::settings::SettingsError::Feature("bedrock").into())
}

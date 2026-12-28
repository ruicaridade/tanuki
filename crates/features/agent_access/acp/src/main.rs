mod agent;
mod approvals;
mod client;
mod editor;
mod errors;
mod narration;
mod prompt;
mod protocol;
mod sessions;
mod settings;
mod team;
mod turn;

use std::io::stderr;
use std::process::ExitCode;

use tracing::error;
use tracing_subscriber::EnvFilter;

use crate::agent::Agent;
use crate::client::TanukiClient;
use crate::errors::Result;
use crate::sessions::Sessions;
use crate::settings::Settings;

#[tokio::main]
async fn main() -> ExitCode {
    let levels = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt().with_env_filter(levels).with_writer(stderr).init();

    match serve().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!(%error, "tanuki-acp stopped");
            ExitCode::FAILURE
        }
    }
}

async fn serve() -> Result<()> {
    let settings = Settings::from_environment()?;
    let client = TanukiClient::new(&settings)?;
    Agent::new(client, Sessions::new()?, settings.bot).serve().await
}

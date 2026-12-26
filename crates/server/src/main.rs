use clap::{Parser, Subcommand};
use tanuki_core::Tanuki;

#[cfg(feature = "activity")]
use tanuki_activity as _;
#[cfg(feature = "agent-access")]
use tanuki_agent_access as _;
#[cfg(feature = "archive")]
use tanuki_archive as _;
#[cfg(feature = "chat")]
use tanuki_chat as _;
#[cfg(feature = "cloudflare-access")]
use tanuki_cloudflare_access as _;
#[cfg(feature = "composio")]
use tanuki_composio as _;
#[cfg(feature = "computers")]
use tanuki_computers as _;
#[cfg(feature = "dashboard")]
use tanuki_dashboard as _;
#[cfg(feature = "datadog")]
use tanuki_datadog as _;
#[cfg(feature = "github")]
use tanuki_github as _;
#[cfg(feature = "google-drive")]
use tanuki_google_drive as _;
#[cfg(feature = "imessage")]
use tanuki_imessage as _;
#[cfg(feature = "linear")]
use tanuki_linear as _;
#[cfg(feature = "maintenance")]
use tanuki_maintenance as _;
#[cfg(feature = "memory")]
use tanuki_memory as _;
#[cfg(feature = "oidc")]
use tanuki_oidc as _;
#[cfg(feature = "outcomes")]
use tanuki_outcomes as _;
#[cfg(feature = "remote")]
use tanuki_remote::RemoteHarness;
#[cfg(feature = "schedules")]
use tanuki_schedules as _;
#[cfg(feature = "sentry")]
use tanuki_sentry as _;
#[cfg(feature = "skill-packages")]
use tanuki_skill_packages as _;
#[cfg(feature = "slack")]
use tanuki_slack as _;
#[cfg(feature = "telegram")]
use tanuki_telegram as _;
#[cfg(feature = "workflows")]
use tanuki_workflows as _;

#[derive(Parser)]
#[command(name = "tanuki", version, about = "Runs Tanuki")]
struct Arguments {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Bring the database up to date")]
    Migrate,
    #[command(about = "Read the settings and the folder, and say what is wrong with them")]
    Check,
}

#[tokio::main]
async fn main() -> tanuki::Result {
    let arguments = Arguments::parse();
    let tanuki = with_runtimes(Tanuki::from_env()?)?;

    match arguments.command {
        Some(Command::Migrate) => tanuki.migrate().await,
        Some(Command::Check) => tanuki.check().await,
        None => tanuki.run().await,
    }
}

#[cfg(feature = "remote")]
fn with_runtimes(tanuki: Tanuki) -> tanuki::Result<Tanuki> {
    Ok(RemoteHarness::from_env()?.into_iter().fold(tanuki, Tanuki::plugin))
}

#[cfg(not(feature = "remote"))]
fn with_runtimes(tanuki: Tanuki) -> tanuki::Result<Tanuki> {
    Ok(tanuki)
}

use clap::{Parser, Subcommand};
use tanuki_core::Tanuki;

#[cfg(feature = "github")]
use tanuki_github as _;
#[cfg(feature = "linear")]
use tanuki_linear as _;
#[cfg(feature = "memory")]
use tanuki_memory as _;
#[cfg(feature = "sentry")]
use tanuki_sentry as _;
#[cfg(feature = "slack")]
use tanuki_slack as _;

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
}

#[tokio::main]
async fn main() -> tanuki::Result {
    let arguments = Arguments::parse();
    let tanuki = Tanuki::from_env()?;

    match arguments.command {
        Some(Command::Migrate) => tanuki.migrate().await,
        None => tanuki.run().await,
    }
}

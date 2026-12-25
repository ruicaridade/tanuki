use std::process::ExitCode;

use clap::{Parser, Subcommand};
use tanuki_computer::{init, relay, serve};
use tracing::error;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "tanuki-computer", version)]
struct Arguments {
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Clone, Copy, Subcommand)]
enum Action {
    Init,
    Serve,
    Tools,
}

#[tokio::main]
async fn main() -> ExitCode {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();

    let outcome = match Arguments::parse().command.unwrap_or(Action::Init) {
        Action::Init => init::run().await,
        Action::Serve => serve::run().await.map(|()| ExitCode::SUCCESS),
        Action::Tools => relay::run().await.map(|()| ExitCode::SUCCESS),
    };

    outcome.unwrap_or_else(|failure| {
        error!(%failure, "the computer's program stopped");
        ExitCode::FAILURE
    })
}

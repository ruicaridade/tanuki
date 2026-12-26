mod containers;
mod docker;
mod facts;
mod gateway;
mod isolation;
mod link;
mod place;
mod settings;

use std::error::Error;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use tanuki_adapter::{ServingSettings, log_to_stderr, serve};

use crate::docker::Docker;
use crate::place::Place;
use crate::settings::{GatewaySettings, ScoutSettings, Settings};

#[derive(Parser)]
#[command(name = "tanuki-docker", version, about = "Runs computers as containers on a Docker host")]
struct Arguments {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    #[command(about = "Start and stop computers when Tanuki asks. The only part that talks to Docker")]
    Serve,
    #[command(about = "Carry the computers' traffic to public addresses and nowhere else")]
    Gateway,
    #[command(about = "Write down which addresses and ports belong to this server")]
    Scout,
    #[command(about = "Hold the network of one computer")]
    Link { place: Place },
    #[command(about = "Remove every computer of this installation")]
    Remove {
        #[arg(long, help = "Delete the computers' disks too")]
        disks: bool,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse();
    log_to_stderr();

    match arguments.action {
        Action::Serve => {
            let serving = ServingSettings::from_environment()?;
            let docker = Docker::connect(Settings::from_environment()?).await?;
            serve(serving, Arc::new(docker)).await
        }
        Action::Gateway => Ok(gateway::run(GatewaySettings::from_environment()?).await?),
        Action::Scout => Ok(facts::scout(ScoutSettings::from_environment()?).await?),
        Action::Link { place } => Ok(link::run(place).await?),
        Action::Remove { disks } => {
            let docker = Docker::connect(Settings::from_environment()?).await?;
            Ok(docker.remove_everything(disks).await?)
        }
    }
}

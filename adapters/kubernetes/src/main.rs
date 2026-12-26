mod cluster;
mod isolation;
mod manifests;
mod settings;

use std::error::Error;
use std::sync::Arc;

use clap::Parser;
use tanuki_adapter::{ServingSettings, log_to_stderr, serve};

use crate::cluster::Cluster;
use crate::settings::Settings;

#[derive(Parser)]
#[command(name = "tanuki-kubernetes", version, about = "Runs computers as pods in a Kubernetes cluster")]
struct Arguments;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    Arguments::parse();
    log_to_stderr();

    let serving = ServingSettings::from_environment()?;
    let cluster = Cluster::connect(Settings::from_environment()?).await?;
    serve(serving, Arc::new(cluster)).await
}

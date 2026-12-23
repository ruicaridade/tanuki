use std::process::ExitCode;

use tanuki_worker::selection::select;
use tanuki_worker::settings::WorkerSettings;
use tanuki_worker::worker::{RuntimeWorker, Shutdown};
use tokio::signal::ctrl_c;
use tokio::signal::unix::{SignalKind, signal};
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    let levels = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(levels).init();

    match serve().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!(%error, "the worker couldn't start");
            ExitCode::FAILURE
        }
    }
}

async fn serve() -> tanuki_worker::Result<()> {
    let settings = WorkerSettings::from_environment()?;
    let environment = select(&settings).await?;
    let worker = RuntimeWorker::new(settings, environment)?;

    let shutdown = Shutdown::default();
    tokio::spawn(watch(shutdown.clone()));

    info!("the worker is waiting for turns");
    worker.serve(&shutdown).await;
    Ok(())
}

async fn watch(shutdown: Shutdown) {
    let Ok(mut terminations) = signal(SignalKind::terminate()) else {
        return;
    };

    loop {
        tokio::select! {
            _ = terminations.recv() => shutdown.draining.cancel(),
            _ = ctrl_c() => shutdown.stopping.cancel(),
        }
    }
}

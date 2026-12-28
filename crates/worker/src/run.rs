use std::process::ExitCode;
use std::sync::Arc;

use futures::future::join_all;
use tanuki_protocol::{AccountWorker, VERSION};
use tanuki_provider::Provider;
use tokio::signal::ctrl_c;
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

use crate::accounts::AccountKeeper;
use crate::channel::http_client;
use crate::error::Result;
use crate::harness::AgentHarness;
use crate::selection::select;
use crate::settings::WorkerSettings;
use crate::worker::{RuntimeWorker, Shutdown};

pub async fn run() -> ExitCode {
    let levels = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(levels).init();

    match serve_from_environment().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!(%error, "the worker couldn't start");
            ExitCode::FAILURE
        }
    }
}

pub async fn serve(settings: WorkerSettings, provider: Arc<dyn Provider>) -> Result<()> {
    serve_until(watch_signals(), settings, provider).await
}

async fn serve_until(
    shutdown: Shutdown,
    settings: WorkerSettings,
    provider: Arc<dyn Provider>,
) -> Result<()> {
    let harness = Arc::new(AgentHarness::new(provider.clone()));
    let worker = RuntimeWorker::new(settings.clone(), harness).await?;
    let workers: Vec<_> = (0..settings.turns.get()).map(|_| worker.twin()).collect();
    let keeper = AccountKeeper {
        worker: AccountWorker {
            version: VERSION,
            workers: workers.iter().map(RuntimeWorker::identifier).collect(),
        },
        client: http_client()?,
        settings,
        provider,
    };

    info!("the worker is waiting for turns");
    let served = CancellationToken::new();
    let turns = async {
        join_all(workers.iter().map(|worker| worker.serve(&shutdown))).await;
        served.cancel();
    };

    tokio::join!(keeper.serve(&served), turns);
    Ok(())
}

async fn serve_from_environment() -> Result<()> {
    let settings = WorkerSettings::from_environment()?;
    let shutdown = watch_signals();

    let provider = tokio::select! {
        provider = select(&settings) => provider?,
        () = shutdown.draining.cancelled() => return Ok(()),
        () = shutdown.stopping.cancelled() => return Ok(()),
    };
    serve_until(shutdown, settings, provider).await
}

fn watch_signals() -> Shutdown {
    let shutdown = Shutdown::default();
    tokio::spawn(watch(shutdown.clone()));
    shutdown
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

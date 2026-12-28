mod manifest;
mod process;
mod programs;
mod routes;
mod settings;

use std::error::Error;
use std::io;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::programs::Programs;
use crate::settings::Settings;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(io::stderr).init();

    let settings = Settings::load()?;
    let programs = Arc::new(Programs::new(settings.folders()));
    let listener = TcpListener::bind(settings.address).await?;
    let router = routes::router(programs.clone(), settings.token)?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    info!(address = %settings.address, "waiting for Tanuki");

    tokio::select! {
        ended = axum::serve(listener, router) => ended?,
        () = programs.retire() => {}
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
    }

    programs.stop().await;
    Ok(())
}

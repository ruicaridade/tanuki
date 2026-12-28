use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::listener::Listening;
use crate::routes::routes;
use crate::{Plugin, Refusal};

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("PORT must be the port to listen on")]
    Port,
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("the plugin couldn't start: {0}")]
    Start(#[from] Refusal),
}

pub async fn serve(plugin: impl Plugin) -> Result<(), ServeError> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(io::stderr).init();

    let port: u16 = std::env::var("PORT").ok().and_then(|port| port.parse().ok()).ok_or(ServeError::Port)?;
    plugin.start().await?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let mut terminate = signal(SignalKind::terminate())?;
    info!(port, "waiting for Tanuki");

    let listening = Arc::<Listening>::default();

    axum::serve(listener, routes(plugin, listening.clone()))
        .with_graceful_shutdown(async move {
            terminate.recv().await;
            listening.stop();
        })
        .await?;
    Ok(())
}

use std::error::Error;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use axum_server::Server;
use axum_server::tls_rustls::RustlsConfig;
use hyper_util::rt::TokioTimer;
use rustls::crypto::aws_lc_rs;
use tokio::signal::unix::{SignalKind, signal};
use tokio::time::{MissedTickBehavior, interval, timeout};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use crate::Adapter;
use crate::routes::router;
use crate::settings::ServingSettings;

const HEADER_LIMIT: Duration = Duration::from_secs(10);
const CLEAN_EVERY: Duration = Duration::from_secs(60);
const CLEAN_AGAIN: Duration = Duration::from_secs(5);
const CLEAN_LIMIT: Duration = Duration::from_secs(300);

pub fn log_to_stderr() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(io::stderr).init();
}

pub async fn serve(settings: ServingSettings, adapter: Arc<dyn Adapter>) -> Result<(), Box<dyn Error>> {
    aws_lc_rs::default_provider().install_default().ok();
    let routes = router(adapter.clone(), &settings.token).into_make_service();
    let mut terminate = signal(SignalKind::terminate())?;
    info!(address = %settings.address, "waiting for Tanuki");

    let serving = async {
        match settings.certificate.zip(settings.key) {
            Some((certificate, key)) => {
                let tls = RustlsConfig::from_pem(certificate.into(), key.into()).await?;
                patient(axum_server::bind_rustls(settings.address, tls)).serve(routes).await
            }
            None => patient(axum_server::bind(settings.address)).serve(routes).await,
        }
    };

    tokio::select! {
        ended = serving => Ok(ended?),
        () = clean(&*adapter) => Ok(()),
        _ = terminate.recv() => Ok(()),
    }
}

fn patient<Address, Acceptor>(mut server: Server<Address, Acceptor>) -> Server<Address, Acceptor>
where
    Address: axum_server::Address,
{
    server.http_builder().http1().timer(TokioTimer::new()).header_read_timeout(HEADER_LIMIT);
    server
}

async fn clean(adapter: &dyn Adapter) {
    let mut ticks = interval(CLEAN_EVERY);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        ticks.tick().await;

        match timeout(CLEAN_LIMIT, adapter.clean()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                warn!(%error, "what is left of old computers couldn't be removed");
                ticks.reset_after(CLEAN_AGAIN);
            }
            Err(_) => warn!("removing what is left of old computers took too long"),
        }
    }
}

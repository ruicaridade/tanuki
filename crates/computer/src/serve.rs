use std::env;
use std::fs;
use std::io;
use std::net::{Ipv6Addr, SocketAddr};
use std::sync::Arc;

use axum_server::tls_rustls::RustlsConfig;
use rustls::crypto::aws_lc_rs;
use tokio::signal::unix::{SignalKind, signal};

use crate::browser::Browser;
use crate::disk::Disk;
use crate::files::Files;
use crate::jobs::Jobs;
use crate::network::Guard;
use crate::processes::hide;
use crate::routes::{Computer, router};
use crate::settings::Settings;
use crate::skills::Skills;
use crate::tools::FileTools;

pub async fn run() -> io::Result<()> {
    hide();
    aws_lc_rs::default_provider().install_default().ok();
    let settings = Settings::from_env()?;
    fs::create_dir_all(settings.run.join("logs"))?;

    let tls = RustlsConfig::from_pem(settings.certificate.into(), settings.key.into()).await?;
    let disk = Arc::new(Disk::new(settings.home.clone(), settings.disk_bytes));
    let jobs = Arc::new(Jobs::new(settings.home.clone(), settings.run.clone(), disk.clone()));
    let browser = Arc::new(Browser::new(settings.browser, settings.home.clone(), settings.browser_idle));
    let computer = Arc::new(Computer {
        browser: browser.clone(),
        token: settings.token,
        guard: Guard::open(settings.allow_open_network),
        jobs: jobs.clone(),
        disk,
        files: Files::open(&settings.home, &env::temp_dir())?,
        tools: FileTools::new(settings.home),
        skills: Skills(settings.run.join("skills")),
    });

    let mut terminate = signal(SignalKind::terminate())?;
    let address = SocketAddr::from((Ipv6Addr::UNSPECIFIED, settings.port));
    let server = axum_server::bind_rustls(address, tls).serve(router(computer.clone()).into_make_service());
    let guard = async {
        if !settings.allow_open_network {
            computer.guard.watch(&settings.blocked, settings.check.as_deref()).await;
        }
        std::future::pending::<()>().await;
    };

    tokio::select! {
        ended = server => ended,
        () = guard => Ok(()),
        () = jobs.sweep() => Ok(()),
        () = browser.close_unused() => Ok(()),
        _ = terminate.recv() => {
            tokio::join!(jobs.stop_all(), browser.stop());
            Ok(())
        }
    }
}

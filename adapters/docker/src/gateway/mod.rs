mod names;
mod passage;
mod rules;

use std::io;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ipnet::Ipv4Net;
pub use passage::{GatewayRequest, ask};
use tanuki_adapter::protocol::MachineNetwork;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::Mutex;
use tokio::time::interval;
use tracing::{info, warn};

use crate::facts::{HostFacts, Link, Route, ask_ip};
use crate::link::{load_rules, run_ip};
use crate::place::{PREFIX_LENGTH, Place};
use crate::settings::GatewaySettings;

const LOOK_EVERY: Duration = Duration::from_secs(5);

pub struct Gateway {
    facts: PathBuf,
    blocked: Vec<Ipv4Net>,
    outside: String,
    loaded: Mutex<String>,
}

pub async fn run(settings: GatewaySettings) -> io::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    let gateway = Arc::new(Gateway {
        facts: settings.facts,
        blocked: settings.blocked_networks,
        outside: find_outside().await?,
        loaded: Mutex::default(),
    });

    load_rules(&rules::ruleset(&gateway.outside, None)).await?;
    info!(outside = gateway.outside, "waiting for computers");

    tokio::select! {
        ended = names::answer(settings.resolver) => ended,
        ended = passage::accept(gateway.clone(), &settings.socket) => ended,
        () = gateway.keep_current() => Ok(()),
        _ = terminate.recv() => Ok(()),
    }
}

impl Gateway {
    async fn keep_current(&self) {
        let mut ticks = interval(LOOK_EVERY);

        loop {
            ticks.tick().await;
            if let Err(error) = self.refresh().await {
                warn!(%error, "computers can't reach the internet until this is fixed");
            }
        }
    }

    pub async fn refresh(&self) -> io::Result<()> {
        let mut loaded = self.loaded.lock().await;
        let facts = HostFacts::read(&self.facts).await;
        let closed = facts.as_ref().ok().map(|facts| rules::closed_networks(facts, &self.blocked));
        let wanted = rules::ruleset(&self.outside, closed.as_deref());

        if *loaded != wanted {
            load_rules(&wanted).await?;
            *loaded = wanted;
        }
        facts?;
        open_ways_out().await
    }
}

async fn open_ways_out() -> io::Result<()> {
    let links: Vec<Link> = ask_ip(&["-4", "address"]).await?;

    for link in links {
        let addresses: Vec<_> = link.addr_info.iter().filter_map(|address| address.local).collect();
        let places = addresses.iter().filter_map(|address| match address {
            IpAddr::V4(address) => Place::with_gateway(*address),
            IpAddr::V6(_) => None,
        });

        for place in places.filter(|place| place.network == MachineNetwork::Public) {
            if !addresses.contains(&place.way_out().into()) {
                let address = format!("{}/{PREFIX_LENGTH}", place.way_out());
                run_ip(&["address", "add", &address, "dev", &link.ifname]).await?;
            }
        }
    }

    Ok(())
}

async fn find_outside() -> io::Result<String> {
    let routes: Vec<Route> = ask_ip(&["-4", "route", "show", "default"]).await?;
    let outside = routes.into_iter().find_map(|route| route.dev);
    outside.ok_or_else(|| io::Error::other("the gateway has no network that leads outside"))
}

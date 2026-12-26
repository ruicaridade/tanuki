use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::process::Command;
use tokio::signal::unix::{SignalKind, signal};
use tokio::time::interval;
use tracing::warn;

use crate::settings::ScoutSettings;

const LOOK_EVERY: Duration = Duration::from_secs(5);
const STALE_AFTER: TimeDelta = TimeDelta::seconds(30);
const SMALLEST_PREFIX: u8 = 8;
const LISTENING: &str = "0A";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostFacts {
    pub seen_at: DateTime<Utc>,
    pub addresses: Vec<IpAddr>,
    pub networks: Vec<Ipv4Net>,
    pub ports: Vec<u16>,
}

#[derive(Deserialize)]
pub struct Link {
    pub ifname: String,
    #[serde(default)]
    pub addr_info: Vec<LinkAddress>,
}

#[derive(Deserialize)]
pub struct LinkAddress {
    pub local: Option<IpAddr>,
}

#[derive(Deserialize)]
pub struct Route {
    pub dst: String,
    pub dev: Option<String>,
}

impl HostFacts {
    pub async fn read(path: &Path) -> io::Result<Self> {
        let facts: Self = serde_json::from_slice(&fs::read(path).await?)?;

        if Utc::now() - facts.seen_at > STALE_AFTER {
            return Err(io::Error::other("nobody has looked at this server's addresses lately"));
        }
        Ok(facts)
    }

    async fn look() -> io::Result<Self> {
        let links: Vec<Link> = ask_ip(&["address"]).await?;
        let routes: Vec<Route> = ask_ip(&["-4", "route", "show", "table", "all"]).await?;

        let addresses = links.iter().flat_map(|link| &link.addr_info).filter_map(|address| address.local);
        let networks = routes.iter().filter_map(|route| network(&route.dst));

        Ok(Self {
            seen_at: Utc::now(),
            addresses: sorted(addresses.filter(|address| !address.is_loopback() && !is_link_local(address))),
            networks: sorted(networks),
            ports: sorted(
                [listening("/proc/net/tcp").await?, listening("/proc/net/tcp6").await.unwrap_or_default()]
                    .concat()
                    .into_iter(),
            ),
        })
    }

    async fn write(&self, path: &Path) -> io::Result<()> {
        let draft = path.with_extension("draft");
        fs::write(&draft, serde_json::to_vec(self)?).await?;
        fs::rename(&draft, path).await
    }
}

pub async fn scout(settings: ScoutSettings) -> io::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut ticks = interval(LOOK_EVERY);

    loop {
        tokio::select! {
            _ = ticks.tick() => {}
            _ = terminate.recv() => return Ok(()),
        }

        let written = match HostFacts::look().await {
            Ok(facts) => facts.write(&settings.facts).await,
            Err(error) => Err(error),
        };
        if let Err(error) = written {
            warn!(%error, "this server's addresses couldn't be read");
        }
    }
}

pub async fn ask_ip<Shape: for<'de> Deserialize<'de>>(arguments: &[&str]) -> io::Result<Shape> {
    let answer = Command::new("ip").arg("-json").args(arguments).output().await?;

    if !answer.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&answer.stderr).trim().to_owned()));
    }
    Ok(serde_json::from_slice(&answer.stdout)?)
}

fn network(destination: &str) -> Option<Ipv4Net> {
    let network = destination.parse::<Ipv4Net>();
    let network = network.or_else(|_| destination.parse::<Ipv4Addr>().map(Ipv4Net::from)).ok()?;
    (network.prefix_len() >= SMALLEST_PREFIX).then(|| network.trunc())
}

fn is_link_local(address: &IpAddr) -> bool {
    matches!(address, IpAddr::V6(address) if address.is_unicast_link_local())
}

async fn listening(path: &str) -> io::Result<Vec<u16>> {
    let table = fs::read_to_string(path).await?;

    Ok(table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split_whitespace().skip(1);
            let (address, port) = fields.next()?.split_once(':')?;
            let state = fields.nth(1)?;
            let loopback = match address.len() {
                8 => address.ends_with("7F"),
                _ => address == "00000000000000000000000001000000",
            };
            (state == LISTENING && !loopback).then(|| u16::from_str_radix(port, 16).ok()).flatten()
        })
        .collect())
}

fn sorted<Item: Ord>(items: impl Iterator<Item = Item>) -> Vec<Item> {
    let mut items: Vec<Item> = items.collect();
    items.sort_unstable();
    items.dedup();
    items
}

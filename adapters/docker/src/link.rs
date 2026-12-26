use std::io;
use std::process::Stdio;

use tanuki_adapter::protocol::MachineNetwork;
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::signal::unix::{SignalKind, signal};

use crate::place::Place;

pub const READY: &str = "the network is ready";

const RULES: &str = "table inet tanuki {
  chain output {
    type filter hook output priority -300; policy accept;
    ip daddr 127.0.0.11 drop
  }
}
";

pub async fn run(place: Place) -> io::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    load_rules(RULES).await?;

    let resolver = match place.network {
        MachineNetwork::Public => {
            run_ip(&["route", "replace", "default", "via", &place.way_out().to_string()]).await?;
            format!("nameserver {}\n", place.gateway())
        }
        MachineNetwork::Offline => String::new(),
    };
    fs::write("/etc/resolv.conf", resolver).await?;

    println!("{READY}");
    terminate.recv().await;
    Ok(())
}

pub async fn run_ip(arguments: &[&str]) -> io::Result<()> {
    let answer = Command::new("ip").args(arguments).output().await?;
    succeeded(answer.status.success(), &answer.stderr)
}

pub async fn load_rules(rules: &str) -> io::Result<()> {
    let mut loading = Command::new("nft")
        .args(["--file", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;

    if let Some(mut input) = loading.stdin.take() {
        input.write_all(rules.as_bytes()).await?;
    }

    let answer = loading.wait_with_output().await?;
    succeeded(answer.status.success(), &answer.stderr)
}

fn succeeded(success: bool, complaint: &[u8]) -> io::Result<()> {
    if success { Ok(()) } else { Err(io::Error::other(String::from_utf8_lossy(complaint).trim().to_owned())) }
}

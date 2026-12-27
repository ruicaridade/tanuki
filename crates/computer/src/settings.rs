use std::env;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use tanuki_protocol::{BROWSER_IDLE_SECONDS, COMPUTER_HOME, COMPUTER_PORT};

const PRIVATE_VARIABLES: &str = "TANUKI_COMPUTER_";

#[derive(Clone)]
pub struct Settings {
    pub token: String,
    pub certificate: String,
    pub key: String,
    pub blocked: Vec<SocketAddr>,
    pub check: Option<String>,
    pub allow_open_network: bool,
    pub home: PathBuf,
    pub run: PathBuf,
    pub browser: PathBuf,
    pub browser_idle: Duration,
    pub disk_bytes: u64,
    pub port: u16,
}

impl Settings {
    pub fn from_env() -> io::Result<Self> {
        let mut blocked: Vec<SocketAddr> = list("BLOCKED")?;
        let ports: Vec<u16> = list("HOST_PORTS")?;
        for address in list::<IpAddr>("HOST_ADDRESSES")? {
            blocked.extend(ports.iter().map(|port| SocketAddr::new(address, *port)));
        }

        Ok(Self {
            token: required("TOKEN")?,
            certificate: required("CERTIFICATE")?,
            key: required("KEY")?,
            blocked,
            check: optional("CHECK").filter(|command| !command.trim().is_empty()),
            allow_open_network: optional("ALLOW_OPEN_NETWORK").is_some_and(|value| value == "true"),
            home: optional("HOME").unwrap_or_else(|| COMPUTER_HOME.to_owned()).into(),
            run: optional("RUN").unwrap_or_else(|| "/tmp/tanuki".to_owned()).into(),
            browser: optional("BROWSER").unwrap_or_else(|| "chromium".to_owned()).into(),
            browser_idle: Duration::from_secs(
                number("BROWSER_IDLE_SECONDS")?.unwrap_or(BROWSER_IDLE_SECONDS.into()),
            ),
            disk_bytes: number("DISK_BYTES")?.unwrap_or(u64::MAX),
            port: number("PORT")?.unwrap_or(COMPUTER_PORT),
        })
    }
}

pub fn is_private_variable(name: &str) -> bool {
    let hidden = optional("HIDDEN").unwrap_or_default();
    let hidden = hidden.split(',').filter(|prefix| !prefix.is_empty());
    hidden.chain([PRIVATE_VARIABLES]).any(|prefix| name.starts_with(prefix))
}

fn number<Number: FromStr>(name: &str) -> io::Result<Option<Number>> {
    optional(name).map(|value| value.parse().map_err(|_| invalid(name))).transpose()
}

fn list<Entry: FromStr>(name: &str) -> io::Result<Vec<Entry>> {
    let entries = optional(name).unwrap_or_default();
    let entries = entries.split(',').map(str::trim).filter(|entry| !entry.is_empty());
    entries.map(|entry| entry.parse().map_err(|_| invalid(name))).collect()
}

fn optional(name: &str) -> Option<String> {
    env::var(format!("TANUKI_COMPUTER_{name}")).ok()
}

fn required(name: &str) -> io::Result<String> {
    optional(name).filter(|value| !value.is_empty()).ok_or_else(|| invalid(name))
}

fn invalid(name: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, format!("TANUKI_COMPUTER_{name} is missing or invalid"))
}

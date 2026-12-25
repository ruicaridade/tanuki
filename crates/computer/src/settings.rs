use std::env;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;

use tanuki_protocol::{COMPUTER_HOME, COMPUTER_PORT};

pub const PRIVATE_VARIABLES: [&str; 2] = ["TANUKI_COMPUTER_", "KUBERNETES_"];

#[derive(Clone)]
pub struct Settings {
    pub token: String,
    pub certificate: String,
    pub key: String,
    pub blocked: Vec<SocketAddr>,
    pub allow_open_network: bool,
    pub home: PathBuf,
    pub run: PathBuf,
    pub disk_bytes: u64,
    pub port: u16,
}

impl Settings {
    pub fn from_env() -> io::Result<Self> {
        let blocked = optional("BLOCKED").unwrap_or_default();
        let blocked = blocked
            .split(',')
            .filter(|address| !address.is_empty())
            .map(|address| address.parse().map_err(|_| invalid("BLOCKED")))
            .collect::<io::Result<_>>()?;

        Ok(Self {
            token: required("TOKEN")?,
            certificate: required("CERTIFICATE")?,
            key: required("KEY")?,
            blocked,
            allow_open_network: optional("ALLOW_OPEN_NETWORK").is_some_and(|value| value == "true"),
            home: optional("HOME").unwrap_or_else(|| COMPUTER_HOME.to_owned()).into(),
            run: optional("RUN").unwrap_or_else(|| "/tmp/tanuki".to_owned()).into(),
            disk_bytes: number("DISK_BYTES")?.unwrap_or(u64::MAX),
            port: number("PORT")?.unwrap_or(COMPUTER_PORT),
        })
    }
}

fn number<Number: std::str::FromStr>(name: &str) -> io::Result<Option<Number>> {
    optional(name).map(|value| value.parse().map_err(|_| invalid(name))).transpose()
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

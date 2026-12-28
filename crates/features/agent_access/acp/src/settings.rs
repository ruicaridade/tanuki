use std::net::{Ipv4Addr, Ipv6Addr};

use secrecy::SecretString;
use serde::Deserialize;
use url::{Host, Url};

use crate::errors::{AdapterError, Result};

const PREFIX: &str = "TANUKI_";
const ENDPOINT: &str = "/plugins/agent_access/mcp";

#[derive(Deserialize)]
pub struct Settings {
    url: Url,
    pub token: SecretString,
    pub bot: Option<String>,
}

impl Settings {
    pub fn from_environment() -> Result<Self> {
        let settings: Self = envy::prefixed(PREFIX).from_env()?;

        if !is_safe(&settings.url) {
            return Err(AdapterError::Address);
        }

        Ok(settings)
    }

    pub fn endpoint(&self) -> String {
        format!("{}{ENDPOINT}", self.url.as_str().trim_end_matches('/'))
    }
}

fn is_safe(url: &Url) -> bool {
    let loopback = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(address)) => address == Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(address)) => address == Ipv6Addr::LOCALHOST,
        None => return false,
    };
    let plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();

    plain && (url.scheme() == "https" || (url.scheme() == "http" && loopback))
}

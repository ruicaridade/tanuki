use std::fmt;
use std::net::{Ipv6Addr, SocketAddr};

use serde::Deserialize;
use tanuki_protocol::{ADAPTER_PORT, SHORTEST_ADAPTER_TOKEN};
use thiserror::Error;

const PREFIX: &str = "TANUKI_ADAPTER_";

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("{0}")]
    Unreadable(#[from] envy::Error),
    #[error("{PREFIX}TOKEN needs at least {SHORTEST_ADAPTER_TOKEN} characters")]
    ShortToken,
    #[error("set both {PREFIX}CERTIFICATE and {PREFIX}KEY, or neither")]
    HalfCertificate,
    #[error(
        "{PREFIX}CERTIFICATE and {PREFIX}KEY are needed, because plain HTTP shows the token to the network. \
         Set {PREFIX}ALLOW_HTTP=true only on a private container network that nobody else is on, \
         or listen on a loopback address"
    )]
    PlainHttp,
}

#[derive(Clone, Deserialize)]
pub struct ServingSettings {
    #[serde(default = "every_address")]
    pub address: SocketAddr,
    pub token: String,
    #[serde(default)]
    pub certificate: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub allow_http: bool,
}

impl fmt::Debug for ServingSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("ServingSettings").field("address", &self.address).finish_non_exhaustive()
    }
}

impl ServingSettings {
    pub fn from_environment() -> Result<Self, SettingsError> {
        envy::prefixed(PREFIX).from_env::<Self>()?.checked()
    }

    pub fn checked(mut self) -> Result<Self, SettingsError> {
        self.certificate = self.certificate.filter(|text| !text.trim().is_empty());
        self.key = self.key.filter(|text| !text.trim().is_empty());

        if self.token.len() < SHORTEST_ADAPTER_TOKEN {
            return Err(SettingsError::ShortToken);
        }
        if self.certificate.is_some() != self.key.is_some() {
            return Err(SettingsError::HalfCertificate);
        }
        if self.certificate.is_none() && !self.address.ip().is_loopback() && !self.allow_http {
            return Err(SettingsError::PlainHttp);
        }

        Ok(self)
    }
}

fn every_address() -> SocketAddr {
    SocketAddr::from((Ipv6Addr::UNSPECIFIED, ADAPTER_PORT))
}

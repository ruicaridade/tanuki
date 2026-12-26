use std::num::NonZeroU32;
use std::time::Duration;

use garde::Validate;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::Result;
use tanuki::protocol::{BROWSER_IDLE_SECONDS, SHORTEST_ADAPTER_TOKEN};
use tanuki::settings::from_env;
use url::{Host, Url};

use crate::errors::ComputerError;

const ADDRESS: &str = "TANUKI_COMPUTERS_ADAPTER_URL must be an HTTP address without credentials, a query or a \
                       fragment";
const SHORT_TOKEN: &str = "TANUKI_COMPUTERS_ADAPTER_TOKEN needs at least 32 characters";
const PLAIN_HTTP: &str = "TANUKI_COMPUTERS_ADAPTER_URL must use HTTPS, because plain HTTP shows the token to \
                          the network. Set TANUKI_COMPUTERS_ADAPTER_ALLOW_HTTP=true only for a private \
                          container network that nobody else is on";

const _: () = assert!(SHORTEST_ADAPTER_TOKEN == 32);

#[derive(Clone, Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct ComputersSettings {
    pub adapter_url: Url,
    adapter_token: SecretString,
    #[serde(default)]
    adapter_certificate: Option<String>,
    #[serde(default)]
    pub adapter_allow_http: bool,
    #[serde(default = "ComputersSettings::browser")]
    pub browser: bool,
    #[serde(default = "ComputersSettings::browser_idle_seconds")]
    #[garde(range(min = 10))]
    pub browser_idle_seconds: u32,
    #[serde(default = "ComputersSettings::awake_limit")]
    pub awake_limit: NonZeroU32,
    #[serde(default = "ComputersSettings::idle_seconds")]
    #[garde(range(min = 60))]
    pub idle_seconds: u32,
    #[serde(default = "ComputersSettings::background_seconds")]
    pub background_seconds: u32,
    #[serde(default = "ComputersSettings::start_seconds")]
    #[garde(range(min = 10))]
    pub start_seconds: u32,
}

impl ComputersSettings {
    pub fn load() -> Result<Self> {
        from_env("TANUKI_COMPUTERS_")
    }

    pub fn checked(self) -> Result<Self> {
        let url = &self.adapter_url;
        let plain = url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none();

        if !plain || url.host().is_none() || !matches!(url.scheme(), "http" | "https") {
            return Err(ComputerError::Settings(ADDRESS).into());
        }
        if self.adapter_token().len() < SHORTEST_ADAPTER_TOKEN {
            return Err(ComputerError::Settings(SHORT_TOKEN).into());
        }
        if url.scheme() == "http" && !self.is_loopback() && !self.adapter_allow_http {
            return Err(ComputerError::Settings(PLAIN_HTTP).into());
        }

        Ok(self)
    }

    pub fn adapter_token(&self) -> &str {
        self.adapter_token.expose_secret().trim()
    }

    pub fn trusted_certificate(&self) -> Option<&str> {
        self.adapter_certificate.as_deref().filter(|text| !text.trim().is_empty())
    }

    pub fn idle(&self) -> Duration {
        Duration::from_secs(self.idle_seconds.into())
    }

    pub fn background(&self) -> Duration {
        Duration::from_secs(self.background_seconds.into())
    }

    pub fn start(&self) -> Duration {
        Duration::from_secs(self.start_seconds.into())
    }

    fn is_loopback(&self) -> bool {
        match self.adapter_url.host() {
            Some(Host::Domain(name)) => name == "localhost",
            Some(Host::Ipv4(address)) => address.is_loopback(),
            Some(Host::Ipv6(address)) => address.is_loopback(),
            None => false,
        }
    }

    fn browser() -> bool {
        true
    }

    fn browser_idle_seconds() -> u32 {
        BROWSER_IDLE_SECONDS
    }

    fn awake_limit() -> NonZeroU32 {
        const { NonZeroU32::new(4).expect("4 is not zero") }
    }

    fn idle_seconds() -> u32 {
        900
    }

    fn background_seconds() -> u32 {
        6 * 3600
    }

    fn start_seconds() -> u32 {
        240
    }
}

use std::num::{NonZeroU32, NonZeroU64};
use std::time::Duration;

use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use url::{Host, Url};

const PREFIX: &str = "TANUKI_OPENAI_COMPATIBLE_";

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("{0}")]
    Unreadable(#[from] envy::Error),
    #[error("{PREFIX}BASE_URL must be an HTTP address without credentials, a query or a fragment")]
    Address,
    #[error(
        "{PREFIX}BASE_URL must use HTTPS, because plain HTTP lets the network read every conversation. \
         Set {PREFIX}ALLOW_HTTP=true for a service on a network you trust"
    )]
    PlainHttp,
    #[error("{PREFIX}API_KEY is sent only over HTTPS or to this machine, so remove the key or use HTTPS")]
    ExposedKey,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Api {
    #[default]
    Chat,
    Responses,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OpenAiCompatibleSettings {
    pub base_url: Url,
    pub api_key: Option<SecretString>,
    #[serde(default)]
    pub allow_http: bool,
    #[serde(default)]
    pub api: Api,
    pub context_window: Option<NonZeroU32>,
    #[serde(default = "fifteen_minutes")]
    pub read_timeout: NonZeroU64,
}

const fn fifteen_minutes() -> NonZeroU64 {
    NonZeroU64::new(900).expect("900 isn't zero")
}

impl OpenAiCompatibleSettings {
    pub fn from_environment() -> Result<Self, SettingsError> {
        envy::prefixed(PREFIX).from_env::<Self>()?.checked()
    }

    pub fn checked(self) -> Result<Self, SettingsError> {
        let url = &self.base_url;
        let is_plain = url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none();

        if !is_plain || url.host().is_none() || !matches!(url.scheme(), "http" | "https") {
            return Err(SettingsError::Address);
        }
        if self.is_encrypted() || self.is_loopback() {
            return Ok(self);
        }

        if !self.allow_http {
            return Err(SettingsError::PlainHttp);
        }
        if self.key().is_some() {
            return Err(SettingsError::ExposedKey);
        }
        Ok(self)
    }

    pub fn is_encrypted(&self) -> bool {
        self.base_url.scheme() == "https"
    }

    pub fn is_at(&self, domain: &str) -> bool {
        self.base_url.host_str() == Some(domain)
    }

    pub fn address(&self) -> &str {
        self.base_url.as_str().trim_end_matches('/')
    }

    pub fn key(&self) -> Option<&str> {
        self.api_key.as_ref().map(|key| key.expose_secret().trim()).filter(|key| !key.is_empty())
    }

    pub const fn read_timeout(&self) -> Duration {
        Duration::from_secs(self.read_timeout.get())
    }

    fn is_loopback(&self) -> bool {
        match self.base_url.host() {
            Some(Host::Domain(name)) => name == "localhost",
            Some(Host::Ipv4(address)) => address.is_loopback(),
            Some(Host::Ipv6(address)) => address.is_loopback(),
            None => false,
        }
    }
}

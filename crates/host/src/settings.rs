use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki_protocol::PLUGIN_HOST_PORT;

pub const TOKEN: &str = "TANUKI_PLUGIN_HOST_TOKEN";

const PLUGINS: &str = "plugins";
const SHORTEST_TOKEN: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error(transparent)]
    Environment(#[from] envy::Error),
    #[error("{TOKEN} needs at least {SHORTEST_TOKEN} characters")]
    ShortToken,
}

#[derive(Deserialize)]
pub struct Settings {
    #[serde(rename = "plugin_host_token")]
    pub token: SecretString,
    #[serde(rename = "plugin_host_address", default = "loopback")]
    pub address: SocketAddr,
    #[serde(default)]
    bundled_plugins: Option<PathBuf>,
    #[serde(default)]
    folder: Option<PathBuf>,
}

impl Settings {
    pub fn load() -> Result<Self, SettingsError> {
        let settings: Self = envy::prefixed("TANUKI_").from_env()?;

        if settings.token.expose_secret().trim().len() < SHORTEST_TOKEN {
            return Err(SettingsError::ShortToken);
        }

        Ok(settings)
    }

    pub fn folders(&self) -> Vec<PathBuf> {
        let own = self.folder.as_ref().map(|folder| folder.join(PLUGINS));
        self.bundled_plugins.iter().cloned().chain(own).collect()
    }
}

fn loopback() -> SocketAddr {
    (Ipv4Addr::LOCALHOST, PLUGIN_HOST_PORT).into()
}

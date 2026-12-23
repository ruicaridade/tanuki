use std::num::NonZeroU32;

use garde::Validate;
use secrecy::SecretString;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use url::Url;

use crate::error::{Error, Result, Unexpected};
use crate::schema::mcp::{McpDeployment, McpGrant};

#[derive(Clone, Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct Settings {
    #[serde(deserialize_with = "postgres_url")]
    pub database_url: String,
    #[serde(default, deserialize_with = "json")]
    #[garde(dive)]
    pub mcp_servers: Vec<McpDeployment>,
    #[serde(default, deserialize_with = "json")]
    #[garde(dive)]
    pub mcp_grants: Vec<McpGrant>,
    #[serde(default, deserialize_with = "names")]
    pub plugins: Vec<String>,
    #[serde(default, deserialize_with = "names")]
    pub admin_emails: Vec<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub default_model_id: Option<String>,
    #[serde(default = "Settings::turn_timeout")]
    pub turn_timeout: u64,
    #[serde(default = "Settings::turn_request_limit")]
    pub turn_request_limit: NonZeroU32,
    #[serde(default)]
    pub public_url: Option<Url>,
    #[serde(default)]
    pub secret_key: Option<SecretString>,
    #[serde(default = "Settings::health_check_timeout")]
    #[garde(range(min = 0.001))]
    pub health_check_timeout: f64,
    #[serde(default = "Settings::hop_limit")]
    pub hop_limit: u32,
    #[serde(default = "Settings::execution_concurrency")]
    #[garde(range(min = 1))]
    pub execution_concurrency: u32,
    #[serde(default = "Settings::host")]
    pub host: String,
    #[serde(default = "Settings::port")]
    pub port: u16,
}

impl Settings {
    pub fn load() -> Result<Self> {
        from_env("TANUKI_")
    }

    fn turn_timeout() -> u64 {
        900
    }

    fn turn_request_limit() -> NonZeroU32 {
        const { NonZeroU32::new(50).expect("50 is not zero") }
    }

    fn health_check_timeout() -> f64 {
        0.4
    }

    fn hop_limit() -> u32 {
        4
    }

    fn execution_concurrency() -> u32 {
        10
    }

    fn host() -> String {
        "127.0.0.1".to_owned()
    }

    fn port() -> u16 {
        7434
    }
}

pub fn from_env<T>(prefix: &str) -> Result<T>
where
    T: DeserializeOwned + Validate<Context = ()>,
{
    let _ = dotenvy::dotenv();
    let settings: T =
        envy::prefixed(prefix).from_env().map_err(|error| Error::from(Unexpected::new(error)))?;
    settings.validate().map_err(|report| Error::from(Unexpected::new(report)))?;
    Ok(settings)
}

fn postgres_url<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<String, D::Error> {
    let url = String::deserialize(deserializer)?;
    Ok(url.replacen("postgresql+asyncpg://", "postgresql://", 1))
}

pub fn names<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Vec<String>, D::Error> {
    let text = String::deserialize(deserializer)?;
    Ok(text.split(',').map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned).collect())
}

pub fn json<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let text = String::deserialize(deserializer)?;
    serde_json::from_str(&text).map_err(D::Error::custom)
}

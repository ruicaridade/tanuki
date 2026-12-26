use std::num::NonZeroU32;
use std::path::PathBuf;

use axum::http::HeaderName;
use garde::Validate;
use rust_decimal::Decimal;
use secrecy::SecretString;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use url::Url;

use crate::error::{Error, Result, Unexpected};
use crate::schema::mcp::{McpDeployment, McpGrant};
use crate::secrets::hard_to_guess;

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
    pub more_plugins: Vec<String>,
    #[serde(default)]
    pub folder: Option<PathBuf>,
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
    #[garde(inner(custom(hard_to_guess)))]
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
    #[serde(default)]
    pub health_port: Option<u16>,
    #[serde(default = "Settings::connection_limit")]
    pub connection_limit: NonZeroU32,
    #[serde(default)]
    pub api_docs: bool,
    #[serde(default = "Settings::requests_per_minute")]
    pub requests_per_minute: NonZeroU32,
    #[serde(default = "Settings::requests_per_hour")]
    pub requests_per_hour: NonZeroU32,
    #[serde(default, deserialize_with = "header_name")]
    pub client_address_header: Option<HeaderName>,
    #[serde(default = "Settings::address_requests_per_minute")]
    pub address_requests_per_minute: NonZeroU32,
    #[serde(default = "Settings::bots_per_person")]
    pub bots_per_person: u32,
    #[serde(default = "Settings::default_hourly_requests")]
    pub default_hourly_requests: NonZeroU32,
    #[serde(default = "Settings::default_daily_usd")]
    #[garde(custom(positive))]
    pub default_daily_usd: Decimal,
    #[serde(default)]
    #[garde(inner(custom(positive)))]
    pub daily_usd: Option<Decimal>,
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

    fn connection_limit() -> NonZeroU32 {
        const { NonZeroU32::new(2048).expect("2048 is not zero") }
    }

    fn requests_per_minute() -> NonZeroU32 {
        const { NonZeroU32::new(600).expect("600 is not zero") }
    }

    fn requests_per_hour() -> NonZeroU32 {
        const { NonZeroU32::new(12_000).expect("12000 is not zero") }
    }

    fn address_requests_per_minute() -> NonZeroU32 {
        const { NonZeroU32::new(1200).expect("1200 is not zero") }
    }

    fn bots_per_person() -> u32 {
        20
    }

    fn default_hourly_requests() -> NonZeroU32 {
        const { NonZeroU32::new(1000).expect("1000 is not zero") }
    }

    fn default_daily_usd() -> Decimal {
        Decimal::from(50)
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

fn positive(amount: &Decimal, (): &()) -> garde::Result {
    if *amount > Decimal::ZERO { Ok(()) } else { Err(garde::Error::new("must be greater than 0")) }
}

fn header_name<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<HeaderName>, D::Error> {
    String::deserialize(deserializer)?.parse().map(Some).map_err(D::Error::custom)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn load(variables: &[(&str, &str)]) -> Option<Settings> {
        let database = ("DATABASE_URL", "postgres://127.0.0.1/tanuki");
        let variables = variables.iter().chain([&database]);
        let settings: Settings =
            envy::from_iter(variables.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))).ok()?;
        settings.validate().is_ok().then_some(settings)
    }

    #[test]
    fn a_secret_key_is_hard_to_guess() {
        assert!(load(&[]).is_some());
        assert!(load(&[("SECRET_KEY", &"k".repeat(32))]).is_some());

        for guessable in ["", "short", &"k".repeat(31), &" ".repeat(40)] {
            assert!(load(&[("SECRET_KEY", guessable)]).is_none(), "{guessable:?}");
        }
    }

    #[test]
    fn limits_come_from_the_environment() {
        let settings = load(&[
            ("CLIENT_ADDRESS_HEADER", "X-Forwarded-For"),
            ("REQUESTS_PER_MINUTE", "30"),
            ("BOTS_PER_PERSON", "0"),
            ("DEFAULT_DAILY_USD", "2.5"),
            ("DAILY_USD", "100"),
            ("API_DOCS", "true"),
        ])
        .unwrap();
        assert_eq!(settings.client_address_header.unwrap(), "x-forwarded-for");
        assert_eq!((settings.requests_per_minute.get(), settings.bots_per_person), (30, 0));
        assert_eq!(settings.default_daily_usd, Decimal::new(25, 1));
        assert_eq!(settings.daily_usd, Some(Decimal::from(100)));
        assert!(settings.api_docs);

        for (name, value) in
            [("REQUESTS_PER_MINUTE", "0"), ("DAILY_USD", "0"), ("CLIENT_ADDRESS_HEADER", "not a header")]
        {
            assert!(load(&[(name, value)]).is_none(), "{name}");
        }
    }
}

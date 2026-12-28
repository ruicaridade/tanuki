use std::net::{Ipv4Addr, Ipv6Addr};
use std::num::NonZeroUsize;

use secrecy::{ExposeSecret, SecretString};
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use tanuki_protocol::{ModelChoice, OFFERED_MODELS, is_runtime_name};
use thiserror::Error;
use url::{Host, Url};

const PREFIX: &str = "TANUKI_WORKER_";
const SHORTEST_TOKEN: usize = 32;

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("{0}")]
    Unreadable(#[from] envy::Error),
    #[error(
        "the worker connects over HTTPS or loopback, without credentials, a query or a fragment. \
         Set {PREFIX}ALLOW_HTTP=true only for a private container network"
    )]
    Url,
    #[error("the token needs at least {SHORTEST_TOKEN} characters")]
    ShortToken,
    #[error("the runtime name starts with a lowercase letter and holds only a-z, 0-9, `_` and `-`")]
    Name,
    #[error("the provider lists no models itself, so name them in TANUKI_WORKER_MODELS")]
    NoModels,
    #[error(
        "a worker offers at most {OFFERED_MODELS} models, not {0}, so name fewer in TANUKI_WORKER_MODELS"
    )]
    TooManyModels(usize),
    #[error("the model {0:?} needs an ID and a name, and shorter texts than these")]
    Model(String),
    #[error("name the model provider in TANUKI_WORKER_PROVIDER; this worker has {0}")]
    Provider(String),
}

#[derive(Clone, Debug)]
pub struct WorkerSettings {
    pub url: Url,
    pub token: SecretString,
    pub provider: Option<String>,
    pub runtime: String,
    pub models: Vec<ChosenModel>,
    pub turns: NonZeroUsize,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum ChosenModel {
    Named(String),
    Described(ModelChoice),
}

impl WorkerSettings {
    pub fn from_environment() -> Result<Self, SettingsError> {
        envy::prefixed(PREFIX).from_env::<RawSettings>()?.try_into()
    }

    pub fn parse(variables: impl IntoIterator<Item = (String, String)>) -> Result<Self, SettingsError> {
        envy::from_iter::<_, RawSettings>(variables)?.try_into()
    }

    pub fn offer(
        &self,
        provided: Vec<ModelChoice>,
        unlisted: bool,
    ) -> Result<Vec<ModelChoice>, SettingsError> {
        let describe = |chosen: &ChosenModel| match chosen {
            ChosenModel::Described(model) => model.clone(),
            ChosenModel::Named(id) => {
                let known = provided.iter().find(|model| model.model_id == *id);
                known.cloned().unwrap_or_else(|| id.as_str().into())
            }
        };
        let offered = match self.models.is_empty() {
            true => provided,
            false => self.models.iter().map(describe).collect(),
        };

        if offered.is_empty() && !unlisted {
            return Err(SettingsError::NoModels);
        }
        if offered.len() > OFFERED_MODELS {
            return Err(SettingsError::TooManyModels(offered.len()));
        }
        match offered.iter().find(|model| !model.is_valid()) {
            Some(invalid) => Err(SettingsError::Model(invalid.model_id.clone())),
            None => Ok(offered),
        }
    }

    pub fn endpoint(&self) -> String {
        format!("{}/plugins/{}", self.url.as_str().trim_end_matches('/'), self.runtime)
    }
}

#[derive(Deserialize)]
struct RawSettings {
    url: Url,
    #[serde(default)]
    allow_http: bool,
    token: SecretString,
    provider: Option<String>,
    name: Option<String>,
    #[serde(default, deserialize_with = "json")]
    models: Vec<ChosenModel>,
    #[serde(default = "one")]
    turns: NonZeroUsize,
}

const fn one() -> NonZeroUsize {
    NonZeroUsize::MIN
}

fn json<'de, Source, Value>(source: Source) -> Result<Value, Source::Error>
where
    Source: Deserializer<'de>,
    Value: DeserializeOwned,
{
    let text = String::deserialize(source)?;
    serde_json::from_str(&text).map_err(Source::Error::custom)
}

impl TryFrom<RawSettings> for WorkerSettings {
    type Error = SettingsError;

    fn try_from(raw: RawSettings) -> Result<Self, Self::Error> {
        let runtime = raw.name.or_else(|| raw.provider.clone()).unwrap_or_default();

        if !is_safe(&raw.url, raw.allow_http) {
            return Err(SettingsError::Url);
        }
        if raw.token.expose_secret().chars().count() < SHORTEST_TOKEN {
            return Err(SettingsError::ShortToken);
        }
        if !is_runtime_name(&runtime) {
            return Err(SettingsError::Name);
        }

        Ok(Self {
            url: raw.url,
            token: raw.token,
            provider: raw.provider,
            runtime,
            models: raw.models,
            turns: raw.turns,
        })
    }
}

fn is_safe(url: &Url, allow_http: bool) -> bool {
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

    plain && (url.scheme() == "https" || (url.scheme() == "http" && (loopback || allow_http)))
}

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;

use secrecy::{ExposeSecret, SecretString};
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use tanuki_protocol::{EnvironmentKind, HarnessKind, Placement, is_runtime_name};
use thiserror::Error;
use url::{Host, Url};

const PREFIX: &str = "TANUKI_WORKER_";
const SHORTEST_TOKEN: usize = 32;

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("{0}")]
    Unreadable(#[from] envy::Error),
    #[error("the worker connects over HTTPS or loopback, without credentials, a query or a fragment")]
    Url,
    #[error("the token needs at least {SHORTEST_TOKEN} characters")]
    ShortToken,
    #[error("the runtime name starts with a lowercase letter and holds only a-z, 0-9, `_` and `-`")]
    Name,
    #[error("the worker needs at least one model")]
    NoModels,
    #[error("Claude and Codex require a local environment and workspace")]
    NativePlacement,
    #[error("AgentCore requires a runtime ARN and local workers must omit it")]
    RuntimeArn,
    #[error("the worker's registration doesn't match its {0}")]
    Registration(&'static str),
    #[error("this worker was built without the `{0}` feature")]
    Feature(&'static str),
    #[error("a path the shell may use must be absolute")]
    RelativePath,
    #[error("{0} must be a positive number of seconds")]
    Seconds(&'static str),
}

#[derive(Clone, Debug, Default)]
pub struct ShellPaths {
    pub readable: Vec<PathBuf>,
    pub writable: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct WorkerSettings {
    pub url: Url,
    pub token: SecretString,
    pub harness: HarnessKind,
    pub runtime: String,
    pub models: BTreeSet<String>,
    pub placement: Placement,
    pub workspace_dir: PathBuf,
    pub shell_paths: ShellPaths,
    pub runtime_arn: Option<String>,
}

impl WorkerSettings {
    pub fn from_environment() -> Result<Self, SettingsError> {
        envy::prefixed(PREFIX).from_env::<RawSettings>()?.try_into()
    }

    pub fn parse(variables: impl IntoIterator<Item = (String, String)>) -> Result<Self, SettingsError> {
        envy::from_iter::<_, RawSettings>(variables)?.try_into()
    }

    pub fn endpoint(&self) -> String {
        format!("{}/plugins/{}", self.url.as_str().trim_end_matches('/'), self.runtime)
    }
}

#[derive(Deserialize)]
struct RawSettings {
    url: Url,
    token: SecretString,
    #[serde(default = "rig")]
    harness: HarnessKind,
    name: Option<String>,
    #[serde(deserialize_with = "json")]
    models: BTreeSet<String>,
    #[serde(default, deserialize_with = "json")]
    placement: Placement,
    #[serde(default = "workspaces")]
    workspace_dir: PathBuf,
    #[serde(default, deserialize_with = "json")]
    readable_paths: Vec<PathBuf>,
    #[serde(default, deserialize_with = "json")]
    writable_paths: Vec<PathBuf>,
    runtime_arn: Option<String>,
}

const fn rig() -> HarnessKind {
    HarnessKind::Rig
}

fn workspaces() -> PathBuf {
    PathBuf::from("workspaces")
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
        let runtime = raw.name.unwrap_or_else(|| raw.harness.default_runtime().to_owned());
        let remote = raw.placement.environment == EnvironmentKind::AgentCore;

        if !is_safe(&raw.url) {
            return Err(SettingsError::Url);
        }
        if raw.token.expose_secret().chars().count() < SHORTEST_TOKEN {
            return Err(SettingsError::ShortToken);
        }
        if !is_runtime_name(&runtime) {
            return Err(SettingsError::Name);
        }
        if raw.models.is_empty() {
            return Err(SettingsError::NoModels);
        }
        if raw.harness != HarnessKind::Rig && raw.placement != Placement::default() {
            return Err(SettingsError::NativePlacement);
        }
        if remote != raw.runtime_arn.as_deref().is_some_and(is_word) {
            return Err(SettingsError::RuntimeArn);
        }

        if raw.readable_paths.iter().chain(&raw.writable_paths).any(|path| path.is_relative()) {
            return Err(SettingsError::RelativePath);
        }

        Ok(Self {
            url: raw.url,
            token: raw.token,
            harness: raw.harness,
            runtime,
            models: raw.models,
            placement: raw.placement,
            workspace_dir: raw.workspace_dir,
            shell_paths: ShellPaths { readable: raw.readable_paths, writable: raw.writable_paths },
            runtime_arn: raw.runtime_arn,
        })
    }
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && !text.contains(char::is_whitespace)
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

use garde::Validate;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::prelude::*;
use tanuki::protocol::{HarnessKind, IsolationPolicy, Placement, is_runtime_name};
use tanuki::settings::json;

use crate::budget::TRANSFER_BYTES;
use crate::files::FILE_LIMIT;

const TOKEN_LENGTH: usize = 32;

#[derive(Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct DeployedRuntimes {
    #[serde(default, deserialize_with = "json")]
    pub runtimes: Vec<RuntimeSettings>,
    #[serde(default = "transfer_bytes")]
    #[garde(range(min = FILE_LIMIT))]
    pub runtime_transfer_bytes: usize,
}

const fn transfer_bytes() -> usize {
    TRANSFER_BYTES
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimePool {
    pub token: SecretString,
    pub models: Vec<String>,
    #[serde(default)]
    pub placement: Placement,
}

impl RuntimePool {
    pub fn new<Model: Into<String>>(
        token: impl Into<SecretString>,
        models: impl IntoIterator<Item = Model>,
    ) -> Self {
        Self {
            token: token.into(),
            models: models.into_iter().map(Into::into).collect(),
            placement: Placement::default(),
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeSettings {
    pub harness: HarnessKind,
    #[serde(default)]
    pub name: Option<String>,
    pub pools: Vec<RuntimePool>,
    #[serde(default)]
    pub minimum: IsolationPolicy,
}

impl RuntimeSettings {
    pub fn new(harness: HarnessKind, pool: RuntimePool) -> Self {
        Self { harness, name: None, pools: vec![pool], minimum: IsolationPolicy::default() }
    }

    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(self.harness.default_runtime())
    }

    pub fn resumable(&self) -> bool {
        self.harness == HarnessKind::Rig
    }

    pub fn check(&self) -> Result {
        let name = self.name();
        let refuse = |reason: String| Err(PluginError::registration(reason).into());

        if !is_runtime_name(name) {
            return refuse(format!("Invalid runtime name {name:?}"));
        }

        if self.pools.iter().any(|pool| pool.token.expose_secret().chars().count() < TOKEN_LENGTH) {
            return refuse(format!("{name} needs a worker token of at least {TOKEN_LENGTH} characters"));
        }

        if self.pools.is_empty() || self.pools.iter().any(|pool| pool.models.is_empty()) {
            return refuse(format!("{name} needs a worker pool, and each pool needs a model"));
        }

        if self.resumable() {
            return Ok(());
        }

        if self.pools.iter().any(|pool| pool.placement != Placement::default()) {
            return refuse(format!("{name} requires a local environment and workspace"));
        }

        if !Placement::default().satisfies(&self.minimum) {
            return refuse(format!("{name} cannot meet the requested isolation policy"));
        }

        Ok(())
    }
}

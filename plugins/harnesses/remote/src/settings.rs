use garde::Validate;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tanuki::prelude::*;
use tanuki::protocol::{IsolationPolicy, is_runtime_name};
use tanuki::settings::json;

const TOKEN_LENGTH: usize = 32;

#[derive(Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct DeployedRuntimes {
    #[serde(default, deserialize_with = "json")]
    pub runtimes: Vec<RuntimeSettings>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimePool {
    pub token: SecretString,
    #[serde(default)]
    pub models: Vec<String>,
}

impl RuntimePool {
    pub fn new(token: impl Into<SecretString>) -> Self {
        Self { token: token.into(), models: Vec::new() }
    }

    pub fn only<Model: Into<String>>(self, models: impl IntoIterator<Item = Model>) -> Self {
        Self { models: models.into_iter().map(Into::into).collect(), ..self }
    }

    pub fn id(&self) -> String {
        hex::encode(&Sha256::digest(self.token.expose_secret())[..8])
    }

    pub fn allows(&self, model: &str) -> bool {
        self.models.is_empty() || self.models.iter().any(|allowed| allowed == model)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeSettings {
    pub name: String,
    pub pools: Vec<RuntimePool>,
    #[serde(default)]
    pub minimum: IsolationPolicy,
}

impl RuntimeSettings {
    pub fn new(name: impl Into<String>, pool: RuntimePool) -> Self {
        Self { name: name.into(), pools: vec![pool], minimum: IsolationPolicy::default() }
    }

    pub fn check(&self) -> Result {
        let name = &self.name;
        let refuse = |reason: String| Err(PluginError::registration(reason).into());

        if !is_runtime_name(name) {
            return refuse(format!("Invalid runtime name {name:?}"));
        }

        if self.pools.iter().any(|pool| pool.token.expose_secret().chars().count() < TOKEN_LENGTH) {
            return refuse(format!("{name} needs a worker token of at least {TOKEN_LENGTH} characters"));
        }

        if self.pools.is_empty() {
            return refuse(format!("{name} needs a worker pool"));
        }

        Ok(())
    }
}

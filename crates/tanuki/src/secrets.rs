use std::borrow::Cow;
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE;
use chrono::Duration;
use fernet::Fernet;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use secrecy::{ExposeSecret, SecretString};
use sha2::{Digest, Sha256};

use crate::context::Context;
use crate::error::{Failure, Result};
use crate::scope::{Dep, provider};

const SHORTEST_SECRET: usize = 32;

#[derive(Debug, thiserror::Error, Failure)]
pub enum SecretError {
    #[error("TANUKI_SECRET_KEY is not set")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "SecretKeyMissingError")]
    KeyMissing,
    #[error("the sealed value can't be read with this key")]
    #[failure(name = "SecretUnreadableError")]
    Unreadable,
}

pub struct Password;

impl JsonSchema for Password {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Password".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "format": "password", "writeOnly": true })
    }
}

#[derive(Clone)]
pub struct SecretSeal {
    fernet: Option<Fernet>,
}

#[provider]
fn provide_seal(context: Dep<Context>) -> Result<Arc<SecretSeal>> {
    Ok(Arc::new(SecretSeal::new(context.settings.secret_key.as_ref())))
}

impl SecretSeal {
    pub fn new(key: Option<&SecretString>) -> Self {
        let derive = |key: &SecretString| BASE64_URL_SAFE.encode(Sha256::digest(key.expose_secret()));
        Self { fernet: key.and_then(|key| Fernet::new(&derive(key))) }
    }

    pub fn available(&self) -> bool {
        self.fernet.is_some()
    }

    pub fn seal(&self, value: &str) -> Result<String> {
        Ok(self.require()?.encrypt(value.as_bytes()))
    }

    pub fn open(&self, sealed: &str) -> Result<String> {
        read(self.require()?.decrypt(sealed))
    }

    pub fn open_within(&self, sealed: &str, max_age: Duration) -> Result<String> {
        let seconds = u64::try_from(max_age.num_seconds()).unwrap_or_default();
        read(self.require()?.decrypt_with_ttl(sealed, seconds))
    }

    fn require(&self) -> Result<&Fernet> {
        self.fernet.as_ref().ok_or_else(|| SecretError::KeyMissing.into())
    }
}

pub fn hard_to_guess(secret: &SecretString, (): &()) -> garde::Result {
    let secret = secret.expose_secret();

    if secret.trim().is_empty() || secret.chars().count() < SHORTEST_SECRET {
        return Err(garde::Error::new(format!("a secret needs at least {SHORTEST_SECRET} characters")));
    }

    Ok(())
}

fn read(opened: std::result::Result<Vec<u8>, fernet::DecryptionError>) -> Result<String> {
    let bytes = opened.map_err(|_| SecretError::Unreadable)?;
    Ok(String::from_utf8(bytes).map_err(|_| SecretError::Unreadable)?)
}

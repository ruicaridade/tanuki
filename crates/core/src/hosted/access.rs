use std::time::Duration;

use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tanuki::clock::utc_now;
use tanuki::error::Unexpected;
use tanuki::plugin::ComputerUse;
use tanuki::prelude::*;
use tanuki::protocol::{CoreAccess, IsolationPolicy};
use tanuki::settings::Settings;

const PURPOSE: &str = "tanuki plugin access";
const SLACK: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct WorkspaceGrant {
    bot_id: Uuid,
    turn_id: Uuid,
    policy: IsolationPolicy,
    pub keeps_existing: bool,
}

impl WorkspaceGrant {
    pub fn new(wanted: ComputerUse, keeps_existing: bool) -> Self {
        Self { bot_id: wanted.bot_id, turn_id: wanted.turn_id, policy: wanted.policy, keeps_existing }
    }

    pub fn wanted(&self) -> ComputerUse {
        ComputerUse { bot_id: self.bot_id, turn_id: self.turn_id, policy: self.policy }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Grant {
    pub cause: Option<Uuid>,
    pub workspace: Option<WorkspaceGrant>,
    pub files: Vec<Uuid>,
    pub from_request: bool,
}

#[derive(Serialize, Deserialize)]
struct Claims {
    aud: String,
    exp: i64,
    #[serde(flatten)]
    grant: Grant,
}

pub struct Access {
    url: String,
    public_url: String,
    turn_timeout_seconds: u64,
    signing: EncodingKey,
    reading: DecodingKey,
}

impl Access {
    pub fn new(settings: &Settings, host_token: &SecretString) -> Result<Self> {
        let secret = settings.secret_key.as_ref().unwrap_or(host_token);
        let key = Sha256::digest(format!("{PURPOSE}:{}", secret.expose_secret()));
        let public_url =
            settings.public_url.as_ref().map(|url| url.as_str().trim_end_matches('/').to_owned());

        Ok(Self {
            url: settings.plugin_api_url(),
            public_url: public_url.unwrap_or_default(),
            turn_timeout_seconds: settings.turn_timeout,
            signing: EncodingKey::from_secret(&key).map_err(Unexpected::new)?,
            reading: DecodingKey::from_secret(&key).map_err(Unexpected::new)?,
        })
    }

    pub fn public_url(&self) -> &str {
        &self.public_url
    }

    pub fn issue(&self, plugin: &str, lifetime: Duration, grant: Grant) -> Result<CoreAccess> {
        let expiry = utc_now() + lifetime + SLACK;
        let claims = Claims { aud: plugin.to_owned(), exp: expiry.timestamp(), grant };
        let token =
            encode(&Header::new(Algorithm::HS256), &claims, &self.signing).map_err(Unexpected::new)?;

        Ok(CoreAccess {
            url: self.url.clone(),
            token,
            public_url: self.public_url.clone(),
            turn_timeout_seconds: self.turn_timeout_seconds,
        })
    }

    pub fn read(&self, token: &str) -> Option<(String, Grant)> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.validate_aud = false;
        validation.leeway = 0;
        validation.set_required_spec_claims(&["exp", "aud"]);

        let claims = decode::<Claims>(token, &self.reading, &validation).ok()?.claims;
        Some((claims.aud, claims.grant))
    }
}
